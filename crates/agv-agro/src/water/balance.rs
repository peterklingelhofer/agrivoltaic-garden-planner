//! The four-stage crop coefficient and the FAO-56 dual coefficient root-zone balance (chapters 7
//! and 8), with the band an irrigation figure is read as

use serde::{Deserialize, Serialize};

use super::{
    at, month_index_of_day, DualKc, GrowthStage, StageCalendar, WaterBalanceRun, DAYS_PER_YEAR,
};
use crate::band::{
    banded, interval, Banded, IntervalKind, UncertaintyContribution, UncertaintySource,
};
use crate::cited::{unsourced_claim, Cited};

/// FAO-56 chapter 9: Kc,min of 0.15 for bare soil, the low end of its 0.15 to 0.20
pub const KC_MIN: f64 = 0.15;
/// The 1.20 cap of FAO-56 equation 99 for Kcb,full, taken without its height term. The balance
/// reads it as equation 72's Kc,max too, whose wet-soil coefficient is the same 1.2
pub const KC_MAX: f64 = 1.2;
/// The canopy cover a planting holds through the initial stage
pub const INITIAL_CANOPY_COVER: f64 = 0.05;
/// The share of peak canopy cover left at the end of the late season
pub const SENESCENT_COVER_SHARE: f64 = 0.6;

/// The share of a season each FAO-56 stage takes
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageSplit {
    pub initial: f64,
    pub development: f64,
    pub mid_season: f64,
    pub late_season: f64,
}

const STAGE_SPLIT: StageSplit = StageSplit {
    initial: 0.2,
    development: 0.3,
    mid_season: 0.3,
    late_season: 0.2,
};

/// FAO-56 Table 11 tabulates stage lengths per crop and per climate. The crop catalog carries none
/// of them, so a planting's sow-to-harvest span is split on a generic four-stage shape instead
pub fn stage_split_claim() -> Cited<StageSplit> {
    unsourced_claim(
        STAGE_SPLIT,
        "Growth-stage lengths are split from the sow and harvest dates on a generic four-stage shape, because FAO-56 Table 11 tabulates them per crop and climate and the catalog carries none of those lengths",
        Some("This moves water demand within the season and leaves its annual total unchanged. Read the seasonal shape as indicative"),
    )
}

/// The first three stages rounded to whole days, and the last taking the rest, never under one
/// day. A season under 4 days reads as 4, which keeps the span positive, where `f64::round` and
/// JavaScript's `Math.round` agree
pub fn stage_calendar_for(planting_day: f64, season_days: f64) -> StageCalendar {
    let span = season_days.max(4.0);
    let shares = STAGE_SPLIT;
    let initial_days = (span * shares.initial).round();
    let development_days = (span * shares.development).round();
    let mid_season_days = (span * shares.mid_season).round();
    StageCalendar {
        planting_day,
        initial_days,
        development_days,
        mid_season_days,
        late_season_days: (span - initial_days - development_days - mid_season_days).max(1.0),
    }
}

/// Where each stage ends, counted in days from planting, and how many days past planting a day is
struct StageBounds {
    initial: f64,
    development: f64,
    mid: f64,
    end: f64,
    since: f64,
}

fn stage_bounds(day_index: f64, calendar: &StageCalendar) -> StageBounds {
    let initial = calendar.initial_days;
    let development = initial + calendar.development_days;
    let mid = development + calendar.mid_season_days;
    let year = DAYS_PER_YEAR as f64;
    StageBounds {
        initial,
        development,
        mid,
        end: mid + calendar.late_season_days,
        since: (((day_index - (calendar.planting_day - 1.0)) % year) + year) % year,
    }
}

fn stage_of(bounds: &StageBounds) -> GrowthStage {
    if bounds.since >= bounds.end {
        GrowthStage::Fallow
    } else if bounds.since < bounds.initial {
        GrowthStage::Initial
    } else if bounds.since < bounds.development {
        GrowthStage::Development
    } else if bounds.since < bounds.mid {
        GrowthStage::MidSeason
    } else {
        GrowthStage::LateSeason
    }
}

/// FAO-56 chapter 9 derives the basal coefficient from ground cover and height. Its equation 97
/// turns leaf area index into effective cover as 1 - exp(-0.7 LAI), with one extinction
/// coefficient for every crop, and equation 98 raises the cover to 1 / (1 + h) before scaling the
/// coefficient. This function is the cover term of equation 97 with the catalog's per-habit
/// `lightExtinctionK` in place of FAO-56's 0.7, and `dual_kc_at` applies equation 98's exponent to
/// it. The habit values are this app's own and are declared unsourced in `HABIT_CANOPY_CLAIM`
/// (`catalog/schema.ts`), so no crop coefficient is invented here and the one departure from
/// FAO-56 is on the ledger
pub fn canopy_cover_from_lai(leaf_area_index: f64, extinction_k: f64) -> f64 {
    (1.0 - (-extinction_k.max(0.1) * leaf_area_index.max(0.0)).exp()).clamp(0.0, 0.99)
}

/// The basal crop coefficient on one day of a planting's calendar. Cover ramps from the initial
/// cover to the peak through development, holds through mid-season and falls to the senescent
/// share by the season's end, and Kcb is `KC_MIN + (KC_MAX - KC_MIN) * cover^(1 / (1 + h))`, the
/// cover term of FAO-56 equation 98. Outside the season the bed is fallow, with no cover and no
/// basal coefficient
pub fn dual_kc_at(
    day_index: f64,
    calendar: &StageCalendar,
    max_canopy_cover: f64,
    height_m: f64,
) -> DualKc {
    let bounds = stage_bounds(day_index, calendar);
    let stage = stage_of(&bounds);
    let ramp = |from: f64, span: f64| {
        if span <= 0.0 {
            1.0
        } else {
            ((bounds.since - from) / span).clamp(0.0, 1.0)
        }
    };
    let cover = match stage {
        GrowthStage::Fallow => 0.0,
        GrowthStage::Initial => INITIAL_CANOPY_COVER,
        GrowthStage::Development => {
            INITIAL_CANOPY_COVER
                + (max_canopy_cover - INITIAL_CANOPY_COVER)
                    * ramp(bounds.initial, calendar.development_days)
        }
        GrowthStage::MidSeason => max_canopy_cover,
        GrowthStage::LateSeason => {
            max_canopy_cover
                * (1.0
                    - (1.0 - SENESCENT_COVER_SHARE) * ramp(bounds.mid, calendar.late_season_days))
        }
    };
    let basal = if cover <= 0.0 {
        0.0
    } else {
        KC_MIN + (KC_MAX - KC_MIN) * cover.powf(1.0 / (1.0 + height_m.max(0.05)))
    };
    DualKc {
        stage,
        basal,
        canopy_cover_fraction: cover,
    }
}

/// One day of a balance run's inputs
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceDay {
    pub et0_mm: f64,
    pub rainfall_mm: f64,
    pub irrigation_mm: f64,
    pub kcb: f64,
    pub canopy_cover_fraction: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceOptions {
    pub total_available_water_mm: f64,
    /// FAO-56's p, the share of total available water a crop draws before stress (equation 83)
    pub depletion_fraction: f64,
    pub total_evaporable_mm: f64,
    pub readily_evaporable_mm: f64,
    /// Refill the root zone on any day that starts at or past the readily available water
    pub auto_irrigate: bool,
}

/// FAO-56 dual-coefficient root-zone balance. Depletion is tracked against total available water,
/// evaporation against a separate surface layer, and the water stress coefficient Ks throttles
/// transpiration once depletion passes the readily available fraction p.
///
/// Each day takes Ke from equation 71, with Kr from equation 74 and the exposed fraction of
/// equation 75, Ks from equation 84, and ET as equation 80's (Ks Kcb + Ke) ET0. Both depletions
/// stay within the bounds of equations 78 and 86. A day's stress and top-up are read from the
/// depletion it starts with, before its rain and irrigation land
pub fn run_water_balance(days: &[BalanceDay], options: &BalanceOptions) -> WaterBalanceRun {
    let total_available = options.total_available_water_mm.max(1.0);
    let readily_available = options.depletion_fraction.clamp(0.1, 0.8) * total_available;
    let total_evaporable = options.total_evaporable_mm.max(1.0);
    let readily_evaporable = options.readily_evaporable_mm.min(total_evaporable - 0.1);
    let mut root_depletion = 0.0;
    let mut surface_depletion = 0.0;
    let mut crop_et_mm = 0.0;
    let mut actual_et_mm = 0.0;
    let mut rainfall_mm = 0.0;
    let mut irrigation_mm = 0.0;
    let mut stress_days = 0;

    for day in days {
        let reduction = if surface_depletion <= readily_evaporable {
            1.0
        } else {
            ((total_evaporable - surface_depletion) / (total_evaporable - readily_evaporable))
                .clamp(0.0, 1.0)
        };
        let exposed = (1.0 - day.canopy_cover_fraction).clamp(0.01, 1.0);
        let evaporation_kc = (reduction * (KC_MAX - day.kcb).max(0.0)).min(exposed * KC_MAX);
        let stress = if root_depletion <= readily_available {
            1.0
        } else {
            ((total_available - root_depletion) / (total_available - readily_available))
                .clamp(0.0, 1.0)
        };
        let top_up = if options.auto_irrigate && root_depletion >= readily_available {
            root_depletion
        } else {
            0.0
        };
        let applied = day.irrigation_mm + top_up;
        let potential = (day.kcb + evaporation_kc) * day.et0_mm;
        let actual = (day.kcb * stress + evaporation_kc) * day.et0_mm;

        if stress < 1.0 {
            stress_days += 1;
        }
        crop_et_mm += potential;
        actual_et_mm += actual;
        rainfall_mm += day.rainfall_mm;
        irrigation_mm += applied;
        root_depletion =
            (root_depletion - day.rainfall_mm - applied + actual).clamp(0.0, total_available);
        surface_depletion = (surface_depletion - day.rainfall_mm - applied
            + evaporation_kc * day.et0_mm)
            .clamp(0.0, total_evaporable);
    }

    let deficit_mm = (crop_et_mm - actual_et_mm).max(0.0);
    WaterBalanceRun {
        crop_et_mm,
        actual_et_mm,
        deficit_mm,
        deficit_fraction: if crop_et_mm <= 0.0 {
            0.0
        } else {
            deficit_mm / crop_et_mm
        },
        rainfall_mm,
        irrigation_mm,
        stress_days,
    }
}

/// Each month's normal rainfall spread evenly over its days, the daily rain a site-level balance
/// reads. A month past the end of the normals reads as dry
pub fn daily_rainfall_from_normals(monthly_precip_mm: &[f64]) -> Vec<f64> {
    (0..DAYS_PER_YEAR)
        .map(|day| {
            let month = month_index_of_day(day as f64);
            at(monthly_precip_mm, month) / f64::from(crate::clock::MONTH_LENGTH_DAYS[month])
        })
        .collect()
}

/// A millimeter figure as the range between its two soil-capacity ends, at the 0.8 confidence the
/// water limitation's band carries, with the soil water named as what sets its width
pub fn millimeter_band(low: f64, high: f64, note: &str) -> Banded {
    banded(
        interval(low.min(high), low.max(high)),
        0.8,
        IntervalKind::Range,
        UncertaintySource::SoilWater,
        vec![UncertaintyContribution {
            source: UncertaintySource::SoilWater,
            half_width_fraction: (high - low).abs() / 2.0 / ((high + low).abs() / 2.0).max(1.0),
            note: note.to_owned(),
        }],
    )
}
