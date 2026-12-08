//! A place's climate summarized from weather: frost dates at five exceedance percentiles,
//! degree-days, chill in three metrics, heat days, a year's monthly normals and the water index.
//!
//! `agronomy` ports `src/data/agronomy.ts`, the figures read off a year of hourly weather, and
//! `year` ports the year half of `src/data/site.ts`, which recomputes a site for one measured
//! year. Resolving a site from the network stays in TypeScript, since it's a fetch.
//!
//! Each function does the TypeScript's arithmetic in the TypeScript's order. A `Float32Array` is
//! a `Vec<f32>`, and every value the TypeScript stores in one is rounded to `f32` at the same
//! step, because the next line reads the stored value back. Every other number is an `f64`, each
//! sum folds from +0.0 in the TypeScript's order, and `Math.max` and `Math.min` are `math_max`
//! and `math_min` below, so a NaN comes out where JavaScript gives one

mod agronomy;
mod year;

pub use agronomy::{
    accumulated_gdd_curve, chill_accumulation, chilling_hours, daily_temperature,
    dynamic_chill_portions, frost_exceedance_curve, gdd_day, heat_days_above,
    is_northern_hemisphere, season_gdd, utah_chill_units, ChillSeason, DailyTemperature,
    CHILL_CEILING_C, CHILL_SEASON_NORTH, CHILL_SEASON_SOUTH, DYNAMIC_A0, DYNAMIC_A1, DYNAMIC_E0,
    DYNAMIC_E1, DYNAMIC_SLOPE, DYNAMIC_THETA_M, EXCEEDANCE_PERCENTILES, FROST_THRESHOLDS_C,
};
pub use year::{normals_of_year, site_for_year, site_water_limitation, DEFAULT_FROST_PERCENTILE};

use crate::clock::DAYS_PER_YEAR;

/// The clock's year length, in the index type the daily vectors are sized with
const DAYS: usize = DAYS_PER_YEAR as usize;

/// The year length as the double the TypeScript computes day numbers in
const YEAR_DAYS: f64 = DAYS_PER_YEAR as f64;

const HOURS_PER_DAY: usize = 24;

/// `at` from `src/data/util.ts` on a `Float32Array`: the stored value widened to a double, or 0
/// past the end, where the TypeScript reads `undefined ?? 0`
fn at(values: &[f32], index: usize) -> f64 {
    values.get(index).copied().map_or(0.0, f64::from)
}

/// `at` with an index the TypeScript computes as a double. Only a whole number from 0 up names an
/// element, so any other index reads 0, as `curve[-1]` and `curve[2.5]` read `undefined` from a
/// typed array
fn at_index(values: &[f32], index: f64) -> f64 {
    if index >= 0.0 && index.fract() == 0.0 {
        values.get(index as usize).copied().map_or(0.0, f64::from)
    } else {
        0.0
    }
}

/// `Math.max` on two doubles: a NaN on either side gives NaN, where `f64::max` returns the other
/// side. A short year leaves its missing days at an infinite minimum, so a season's degree-days
/// can come out as infinity less infinity, which the TypeScript reads as NaN. The two can also
/// part on the sign of a zero, which no figure here can reach
fn math_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min` on two doubles, with a NaN kept as `math_max` keeps it
fn math_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
