//! The site-level half of `src/recommend/calendar.ts`: the season origin and anchors, the
//! monthly-normal curve, day runs and degree-days to maturity. The half that takes a crop waits
//! for the crop calendar's own port

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};

use super::year::{
    at, first_day_of_month, forward_days, wrap_day_of_year, DAYS_PER_YEAR, MONTH_MID_DAY, YEAR_DAYS,
};
use crate::types::{ExceedancePercentile, Site, ThermalRequirement};

/// The point on the year circle every season comparison is measured forward from: the middle of
/// the coldest month. Everything is a forward distance from it, so it has to fall outside the
/// span of season events. An origin between two of them cuts the season in half, and the later
/// event reads as the earlier one.
///
/// A fixed lead before the last spring freeze fails that at a hot site. On Open-Meteo's record
/// Phoenix's last spring freeze is day 35, so a 120 day lead wraps the origin back to day 280, seven
/// weeks into the season it's meant to precede. The midpoint of the frost gap fails too: that
/// record's 50th percentile pair is day 353 to day 9, a gap of 21 days, and every crop with a frost
/// offset of -14 or -28 days starts before that midpoint. The coldest point of the year lies outside
/// both.
/// It comes from the site's own normals, doesn't move with the risk percentile, and is defined in
/// the southern hemisphere and the tropics for the reason it's defined anywhere: some month is the
/// coldest one
pub fn season_origin(monthly_mean_temp_c: &[f64]) -> f64 {
    wrap_day_of_year(MONTH_MID_DAY[coldest_month(monthly_mean_temp_c)])
}

/// Zero-based, the first of the coldest months where two tie. A month past the end of the list
/// reads 0 C, as `at` reads it
fn coldest_month(monthly_mean_temp_c: &[f64]) -> usize {
    let mut coldest = 0;
    for month in 1..MONTH_MID_DAY.len() {
        if at(monthly_mean_temp_c, month) < at(monthly_mean_temp_c, coldest) {
            coldest = month;
        }
    }
    coldest
}

/// Below this many degree-days a day the site supplies no usable heat. The floor only keeps the
/// arithmetic finite
pub const MIN_SEASON_GDD_PER_DAY: f64 = 0.5;

/// A site's season at one frost risk. The two freezes and the origin are days of year
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonAnchors {
    pub last_spring_freeze: f64,
    pub first_fall_freeze: f64,
    pub frost_free_days: f64,
    /// No frost in the record at this percentile. The pair is then the origin, the span the whole
    /// year, and no sentence prints either day as a frost
    pub frost_free: bool,
    /// Years of the record with a frost, which is what a place-step sentence turns on
    pub frost_years: u32,
    pub threshold_c: f64,
    pub origin: f64,
}

/// The frost pair at this risk, measured forward from the season origin. With no frost the year
/// turns over at its coldest point and both anchors sit there, so nothing measured forward from
/// one reaches a frost that never comes. The frost-free days come from the pair, so a season that
/// wraps past new year is measured right. A site with no frost curve reads day 1 to day 365
pub fn season_anchors(site: &Site, percentile: ExceedancePercentile) -> SeasonAnchors {
    let curve = site.frost.first();
    let origin = season_origin(&site.normals.monthly_mean_temp_c);
    let frost_free = curve.is_some_and(|curve| *curve.frost_free.at(percentile));
    let last_spring_freeze = if frost_free {
        origin
    } else {
        curve.map_or(1.0, |curve| *curve.last_spring_freeze.at(percentile))
    };
    let first_fall_freeze = if frost_free {
        origin
    } else {
        curve.map_or(YEAR_DAYS, |curve| *curve.first_fall_freeze.at(percentile))
    };
    let span = forward_days(last_spring_freeze, first_fall_freeze);
    SeasonAnchors {
        last_spring_freeze,
        first_fall_freeze,
        frost_free_days: if span == 0.0 { YEAR_DAYS } else { span },
        frost_free,
        frost_years: curve.map_or(0, |curve| curve.frost_years),
        threshold_c: curve.map_or(0.0, |curve| curve.threshold_c),
        origin,
    }
}

/// `lerp` of `src/data/util.ts`, in its operand order
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Twelve monthly normals read as a continuous curve through the month midpoints, so a day
/// between two midpoints reads the straight line between their values, and the stretch from
/// December's midpoint to January's wraps past new year
pub fn monthly_value_on_day(values: &[f64], day: f64) -> f64 {
    for (index, &middle) in MONTH_MID_DAY.iter().enumerate() {
        let next = (index + 1) % 12;
        let span = forward_days(middle, MONTH_MID_DAY[next]);
        let offset = forward_days(middle, day);
        if offset < span {
            let t = if span == 0.0 { 0.0 } else { offset / span };
            return lerp(at(values, index), at(values, next), t);
        }
    }
    at(values, 0)
}

/// The first day of year, from `from_day` on and wrapping past new year, on which the curve of
/// monthly normals reaches the threshold. `None` when no day of the year does
pub fn first_day_at_or_above(values: &[f64], threshold_c: f64, from_day: f64) -> Option<f64> {
    (0..DAYS_PER_YEAR)
        .map(|step| wrap_day_of_year(from_day + f64::from(step)))
        .find(|&day| monthly_value_on_day(values, day) >= threshold_c)
}

/// A run of consecutive days of year, both ends included, that may wrap past December 31
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayRun {
    pub start: u32,
    pub end: u32,
    pub days: u32,
}

/// `wrap_day_of_year` on a whole day, which it leaves whole
fn wrap_whole_day(day: u32) -> u32 {
    wrap_day_of_year(f64::from(day)) as u32
}

/// The runs of days, wrapping past December 31, on which `fits` holds, longest first. When every
/// day fits, the result is one run of the whole year from the first day of the coldest month,
/// since a sowing at the coolest safe time gives the longest run before the heat. The walk starts
/// on a day that fails and ends on it again, so a run across new year is read whole and the last
/// run is closed. The sort is stable, as JavaScript's is, so runs of one length keep the order the
/// walk found them in. `fits` is called on the same days in the same order as the TypeScript
/// calls it
pub fn day_runs(fits: impl Fn(u32) -> bool, monthly_mean_temp_c: &[f64]) -> Vec<DayRun> {
    let mut first = 1;
    while first <= DAYS_PER_YEAR && fits(first) {
        first += 1;
    }
    if first > DAYS_PER_YEAR {
        let start = first_day_of_month(coldest_month(monthly_mean_temp_c) as u32 + 1);
        return vec![DayRun {
            start,
            end: wrap_whole_day(start - 1),
            days: DAYS_PER_YEAR,
        }];
    }
    let mut runs = Vec::new();
    let mut start = None;
    for step in 1..=DAYS_PER_YEAR {
        let day = wrap_whole_day(first + step);
        if fits(day) {
            start.get_or_insert(day);
        } else if let Some(run_start) = start.take() {
            runs.push(DayRun {
                start: run_start,
                end: wrap_whole_day(day - 1),
                days: forward_days(f64::from(run_start), f64::from(day)) as u32,
            });
        }
    }
    runs.sort_by_key(|run| Reverse(run.days));
    runs
}

/// Days from a sowing until the monthly-mean curve, capped at the crop's upper cutoff, has
/// supplied its degree-days, with the catalog's days to maturity as the floor. `None` when a whole
/// year isn't enough.
///
/// `f64::min` and `f64::max` stand for `Math.min` and `Math.max`. They part on a NaN, which a
/// curve or a requirement that crossed as JSON can't hold, and on the sign of a zero increment,
/// which leaves the sum unchanged
pub fn maturity_days_from(
    thermal: &ThermalRequirement,
    monthly_mean_temp_c: &[f64],
    sow_day: f64,
) -> Option<f64> {
    let mut total = 0.0;
    for step in 0..DAYS_PER_YEAR {
        let value = monthly_value_on_day(
            monthly_mean_temp_c,
            wrap_day_of_year(sow_day + f64::from(step)),
        );
        let capped = match thermal.gdd_upper_cutoff_c {
            None => value,
            Some(cutoff) => value.min(cutoff),
        };
        total += (capped - thermal.gdd_base_c).max(0.0);
        if total >= thermal.gdd_to_maturity {
            return Some(thermal.days_to_maturity.max(f64::from(step + 1)));
        }
    }
    None
}
