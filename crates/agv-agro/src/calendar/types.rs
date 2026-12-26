//! The calendar's values, mirroring `src/types/calendar.ts` field for field.
//!
//! Each union is an internally tagged enum on `kind`, so every value is the one flat object the
//! TypeScript writes. A day of year and a count of days are `f64`, as the clock's are, and a month
//! is a `u32` from 1 to 12. The TypeScript's `frostFree?: true` and `rains?: true` are
//! `Option<bool>` fields under one convention: the calendar sets them to `Some(true)` or leaves
//! them `None`, never `Some(false)`, and a `None` is left out of the JSON, as `JSON.stringify`
//! leaves out a key the object never set. Each struct declares its fields in the order the
//! TypeScript builds the object, so both sides write the keys in one order

use serde::{Deserialize, Serialize};

use crate::types::ExceedancePercentile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlantingMethod {
    StartIndoors,
    DirectSow,
    TransplantOut,
}

/// The freeze a frost offset counts from
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FrostAnchor {
    LastSpringFreeze,
    FirstFallFreeze,
}

/// Which of a short-day crop's two days came later and so dated its harvest, a tie going to
/// maturity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DatedBy {
    ShortDays,
    Maturity,
}

/// What produced a date, so the interface can show why and cite it. Every date carries one
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum CalendarBasis {
    FrostOffset {
        anchor: FrostAnchor,
        offset_days: f64,
        percentile: ExceedancePercentile,
    },
    SoilTemperature {
        min_soil_temp_c: f64,
        /// Set where the record holds no frost at this percentile, so soil temperature is the only
        /// anchor. Only ever `Some(true)`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frost_free: Option<bool>,
        /// Set where a named wet season set this date. Only ever `Some(true)`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rains: Option<bool>,
    },
    CatalogWindow,
    LightWindow {
        first_adequate_month: u32,
    },
    DaysToMaturity {
        backed_off_days: f64,
    },
    DayLength {
        critical_hours: f64,
        /// The first day of the run of short days the harvest counts from
        short_from: f64,
        to_harvest_days: f64,
        /// The crop's days to maturity here, the other of the two days
        maturity_days: f64,
        /// Where the day lengths were read, so another sowing can be dated the same way
        latitude_deg: f64,
        /// Which of the two days came later and so dated this harvest, a tie going to maturity
        dated_by: DatedBy,
    },
    HarvestCalendar {
        /// `None`, written as `null`, for a whole-season crop, which has no single after-freeze
        /// figure
        after_freeze_days: Option<f64>,
        /// The source region's own median frost-free season. `None` wherever `after_freeze_days`
        /// is
        source_season_days: Option<f64>,
        percentile: ExceedancePercentile,
        /// Set where a frost-free site picks a whole-season crop over its longest growing run
        /// instead. Only ever `Some(true)`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frost_free: Option<bool>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlantingWindow {
    pub method: PlantingMethod,
    pub earliest: f64,
    pub recommended: f64,
    pub latest: f64,
    pub basis: CalendarBasis,
    pub citations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarvestWindow {
    pub start: f64,
    pub end: f64,
    pub basis: CalendarBasis,
}

/// What cuts a season too short: the frost-free span, a frost-free site's warm days, or the days a
/// short-day crop waits for, which come too late for a harvest before the first fall freeze
/// (Decision Record 29)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeasonShortfall {
    Frost,
    Warmth,
    DayLength,
}

/// Whether the dates fit. A calendar that doesn't fit says so and never gives an optimistic date
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum CalendarFeasibility {
    Fits {
        slack_days: f64,
    },
    NeedsIndoorStart {
        /// The weeks under cover before the day it goes out
        weeks_before: f64,
    },
    SeasonTooShort {
        shortfall_days: f64,
        reason: SeasonShortfall,
    },
    LightLimited {
        month: u32,
    },
    NoThermalData,
}

/// One crop's dates in one bed. The interface in `src/types/calendar.ts` lists `harvest` before
/// `successions`, and every function that builds one writes `successions` first, which is the
/// order here
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropCalendar {
    pub crop_id: String,
    pub plantings: Vec<PlantingWindow>,
    pub successions: Vec<f64>,
    pub harvest: HarvestWindow,
    pub feasibility: CalendarFeasibility,
    pub frost_risk_percentile: ExceedancePercentile,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedCalendar {
    pub bed_id: String,
    pub entries: Vec<CropCalendar>,
}
