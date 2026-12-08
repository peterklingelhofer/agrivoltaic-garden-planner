//! The months a garden at a site grows in, from `src/sim/growing-window.ts`. The one definition:
//! the recommender, the state layer and the finder all read it. A drawn deciduous tree's leaf-on
//! months don't, because they follow the Growing Season Index off the site's own weather
//! (Decision Record 26)

use super::year::{at, month_of_day, months_in_window, YEAR_DAYS};
use crate::types::{ExceedancePercentile, GrowingWindow, Site};

/// The usual base of a growing-season degree-day count, and the mean a month has to reach to
/// count as warm
const GROWING_MONTH_MEAN_C: f64 = 10.0;
const WHOLE_YEAR: GrowingWindow = GrowingWindow {
    start_month: 1,
    end_month: 12,
};

/// The three consecutive months with the highest mean temperature, wrapping past December. The
/// first such run wins a tie, and a month past the end of the list reads 0 C, as `?? 0` reads it
fn warmest_quarter(monthly_mean_temp_c: &[f64]) -> GrowingWindow {
    let mut best = 0;
    let mut best_sum = f64::NEG_INFINITY;
    for start in 0..12 {
        let sum = at(monthly_mean_temp_c, start)
            + at(monthly_mean_temp_c, (start + 1) % 12)
            + at(monthly_mean_temp_c, (start + 2) % 12);
        if sum > best_sum {
            best_sum = sum;
            best = start;
        }
    }
    GrowingWindow {
        start_month: best as u32 + 1,
        end_month: ((best + 2) % 12) as u32 + 1,
    }
}

/// With no frost to bound the season, the longest run of months whose mean reaches 10 C: the
/// whole year where every month does, as in the tropics, and the warm half of the year at a mild
/// temperate site. Fewer than three such months falls back to the warmest quarter, as a frosted
/// site does. The whole-year test reads every entry of the list, as `every` does, and the run
/// search reads the first twelve
fn warm_months(monthly_mean_temp_c: &[f64]) -> GrowingWindow {
    let warm: Vec<bool> = monthly_mean_temp_c
        .iter()
        .map(|&value| value >= GROWING_MONTH_MEAN_C)
        .collect();
    if warm.iter().all(|&month| month) {
        return WHOLE_YEAR;
    }
    let (mut best_start, mut best_length) = (0, 0);
    for start in 0..12 {
        let mut length = 0;
        while length < 12 && warm.get((start + length) % 12).copied().unwrap_or(false) {
            length += 1;
        }
        if length > best_length {
            best_start = start;
            best_length = length;
        }
    }
    if best_length < 3 {
        warmest_quarter(monthly_mean_temp_c)
    } else {
        GrowingWindow {
            start_month: best_start as u32 + 1,
            end_month: ((best_start + best_length - 1) % 12) as u32 + 1,
        }
    }
}

/// The months a garden at this site grows in: from the month of the last spring frost to the
/// month of the first autumn frost at the chosen risk, wrapping past new year south of the
/// equator. A record with no frost in it at that risk gives its warm months. A place whose
/// frost-free stretch doesn't reach three months gives its three warmest months, the rule the
/// summer-only far north and a mountain top both land on. A site with no frost curve reads the
/// whole year, day 1 to day 365.
///
/// It reads the frost curve the way `season_anchors` does for a bounded season. The origin that
/// `season_anchors` adds matters only in the frost-free case, where this takes the warm months
pub fn growing_window_for(site: &Site, percentile: ExceedancePercentile) -> GrowingWindow {
    let curve = site.frost.first();
    let frost_free = curve.is_some_and(|curve| *curve.frost_free.at(percentile));
    if frost_free {
        return warm_months(&site.normals.monthly_mean_temp_c);
    }
    let last_spring_freeze = curve.map_or(1.0, |curve| *curve.last_spring_freeze.at(percentile));
    let first_fall_freeze =
        curve.map_or(YEAR_DAYS, |curve| *curve.first_fall_freeze.at(percentile));
    let window = GrowingWindow {
        start_month: month_of_day(last_spring_freeze - 1.0),
        end_month: month_of_day(first_fall_freeze - 1.0),
    };
    if months_in_window(window).len() < 3 {
        warmest_quarter(&site.normals.monthly_mean_temp_c)
    } else {
        window
    }
}
