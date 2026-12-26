//! The garden run forward one season at a time, from `src/types/simulation.ts` (Decision Record
//! 14).
//!
//! Plain data, because the store keeps it and the browser persists it. Seasons and calendar years
//! are whole `u32` numbers, and a share or a day of year is an `f64`

use serde::{Deserialize, Serialize};

use super::economy::{PriceInUse, TypedCost, TypedPayback};
use crate::band::Banded;
use crate::cited::Cited;

/// Which year a season is run on. Every choice but the first names a measured year
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum YearChoice {
    Typical,
    Driest,
    Wettest,
    Hottest,
    Coolest,
    Random,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearSummary {
    /// `None` for the typical year, which is no single year
    pub year: Option<u32>,
    pub label: String,
    pub rainfall_mm: f64,
    /// Whether the rain is the year's own or the thirty-year normal standing in for it
    pub rain_measured: bool,
    pub reference_et_mm: f64,
    pub water_index: f64,
    pub water_limited: bool,
    #[serde(rename = "gddBase10C")]
    pub gdd_base_10c: f64,
    /// An `f64`, as `SeasonAnchors` holds the span between the two frost days
    pub frost_free_days: f64,
    pub last_spring_freeze: f64,
    pub first_fall_freeze: f64,
    #[serde(rename = "heatDaysAbove30C")]
    /// A count in a measured year, and a thirty-year mean, so a fraction, in a resolved site's
    /// normals
    pub heat_days_above_30c: f64,
}

/// What grew in a bed in a season, which is what the rotation rule reads back
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonRecord {
    pub season: u32,
    /// The calendar year the season ran on, `None` for the typical year
    pub year: Option<u32>,
    pub bed_id: String,
    pub crop_id: String,
    pub harvested: bool,
}

/// How a planting's season ended, spelled as the TypeScript's `OutcomeKind` spells it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutcomeKind {
    /// The ground refused it: a rotation rule, named
    Refused,
    /// The climate gate the planner runs refused it: hardiness, chill or heat units
    Climate,
    /// The bed's pH is outside what the crop tolerates
    Soil,
    /// Killed by a frost of this year, at sowing or before the harvest
    Frosted,
    /// The season this year was too short to mature it
    Unripe,
    /// The bed's light refused it: a month below the crop's minimum, more shade than its limit, or
    /// more light than it survives
    TooDark,
    /// No light has been computed for this bed yet
    Unlit,
    Harvested,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlantingOutcome {
    pub bed_id: String,
    pub planting_id: String,
    pub crop_id: String,
    pub kind: OutcomeKind,
    /// The literature's band for this bed and shade, or `None` where nothing could grow
    pub band: Option<Banded>,
    /// What this season actually brought in, as a share of a full crop
    pub realized: f64,
    pub pest_pressure: f64,
    pub drought_penalty: f64,
    /// Measured rules that applied, so the panel can name what helped and what competed
    pub companions: Vec<String>,
    /// Unmeasured rules that applied, which is a trial of them
    pub tried: Vec<String>,
    pub explanation: String,
    /// The first fall frost of the year, on a harvested planting whose harvest window ran past it:
    /// the frost cut the picking short, with some of the crop already picked. Left out of the JSON
    /// on every other outcome, and missing from reports saved before the field existed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frost_cut_day: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub id: String,
    pub text: String,
    pub bed_id: Option<String>,
}

/// The payback a season reports: the benchmark's band, or the typed cost's point.
///
/// Untagged, as the TypeScript's union is. The cited band is tried first, and a typed payback has
/// no `provenance` key, so an object reads as exactly one of the two
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PaybackYears {
    /// The build-cost band over one year of electricity, a derived record in the TypeScript
    Benchmark(Cited<Banded>),
    Typed(TypedPayback),
}

/// What the panels cost, what a year of them was worth, and what the planting asks of you.
///
/// Bounded on purpose (Decision Record 14.2): it sits below the standing and out of the verdict
/// and every score, because whether a garden is worth building is a separate question from
/// whether it pays back. A field is `None` where the thing it needs is missing. It never holds a
/// zero there, since "no array" and "an array worth nothing" are different answers.
///
/// Labor is a count of jobs: nothing in this corpus prices an hour of a gardener's time, so the
/// rules' own `requiresManagement` sentences are listed and left unpriced
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonEconomy {
    /// Building an array like this one, as a range across the three crop-mount structures.
    /// `None` with no arrays. The TypeScript types it as a derived record
    pub build_cost_usd: Option<Cited<Banded>>,
    /// What the grower typed the panels cost, which stands in for the benchmark. `None` when
    /// nothing was typed
    pub installed_cost: Option<TypedCost>,
    /// This year's generation at `price`, in that price's currency. `None` with no arrays and
    /// `None` with no price
    pub electricity_value: Option<f64>,
    /// The price that value was computed at: the EIA state average, the grower's tariff, or
    /// `None` with neither
    pub price: Option<PriceInUse>,
    /// The cost over one year of electricity, simple and undiscounted. `None` where either side is
    /// missing, and `None` where the two are in different currencies, since the benchmark is in US
    /// dollars and a tariff need not be
    pub payback_years: Option<PaybackYears>,
    /// Distinct `requiresManagement` sentences of the rules that applied, in the rules' own words
    pub management_tasks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonReport {
    pub season: u32,
    pub year: YearSummary,
    pub outcomes: Vec<PlantingOutcome>,
    /// Mean realized share across every planting planned, `None` where nothing was planned.
    ///
    /// A refused bed counts as zero, the same as one the frost took, because the standing this
    /// feeds is a land equivalent ratio: per bed of ground, whatever came of the sowing
    pub harvest_index: Option<f64>,
    /// Annual AC from the arrays on this year's weather, `None` with no arrays
    pub energy_kwh: Option<f64>,
    /// The electricity term of the land equivalent ratio: this garden's AC per square meter of
    /// land over the sole-use reference plant's, both on this year's weather. `None` with no
    /// arrays, and a single midpoint, because a standing is read across seasons
    pub energy_share: Option<f64>,
    pub advice: Advice,
    /// The season's money and the jobs its rules ask for. Left out of the JSON while `None`,
    /// because a garden saved before the economy existed has none, and an older report reads back
    /// with no economy block, as a garden with no arrays shows
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economy: Option<SeasonEconomy>,
}

/// A folklore or experimental rule the garden has been running, season by season
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trial {
    pub rule_id: String,
    /// Seasons in which at least one bed ran it: replication across beds isn't more seasons
    pub seasons: u32,
    pub bed_seasons: u32,
    pub total_realized: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationState {
    /// What every draw of the garden is seeded from: 1 until the first season runs, then
    /// `codeOf(site.id) >>> 0` in `src/state/store.ts`, so always a whole `u32`
    pub seed: u32,
    /// Seasons run so far. The next season to run is this plus one
    pub season: u32,
    pub year_choice: YearChoice,
    pub history: Vec<SeasonRecord>,
    /// The most recent reports, newest last
    pub reports: Vec<SeasonReport>,
    pub trials: Vec<Trial>,
    pub revealed: Vec<String>,
}
