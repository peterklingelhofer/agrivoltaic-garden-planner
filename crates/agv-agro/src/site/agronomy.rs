//! Frost dates, degree-days, chill and heat days from a year of hourly weather, from
//! `src/data/agronomy.ts`.
//!
//! A day is 24 hours counted from the series' first hour, as the TypeScript counts it, and an
//! hour past the 365th day is added to that last day. Two of the TypeScript's `Float32Array`
//! stores change the figures, so both are reproduced. The daily mean adds each hour's 24th to the
//! stored mean and stores the sum again, so 24 hours at 1 C average one `f32` step above 1, where
//! the doubles' own mean stores as exactly 1. The degree-day curve keeps its running total as a
//! double and stores each day's total, and a season's degree-days are the difference of two
//! stored days. A port that kept these in `f64` would be a more accurate implementation of a
//! different function.
//!
//! Decision Record 10 gates a crop on these figures: an annual on the season's degree-days and a
//! fruit crop on its chill. The three chill metrics are kept apart, because Luedeling and Brown
//! 2011 found them not interconvertible

use super::{at, at_index, math_max, math_min, DAYS, HOURS_PER_DAY, YEAR_DAYS};
use crate::clock::{forward_days, math_round, DAYS_PER_YEAR};
use crate::types::{
    ByPercentile, ChillAccumulation, ExceedancePercentile, FrostExceedanceCurve, SeasonGdd,
    WeatherYear,
};

// the top of the chilling band, 7.2 C, whose one copy sits beside the cold-winter gate that also
// reads it
pub use crate::stages::CHILL_CEILING_C;

/// The five exceedance levels a frost curve is read at, in the order the TypeScript fills them
pub const EXCEEDANCE_PERCENTILES: [ExceedancePercentile; 5] = [
    ExceedancePercentile::P10,
    ExceedancePercentile::P20,
    ExceedancePercentile::P30,
    ExceedancePercentile::P40,
    ExceedancePercentile::P50,
];

/// The two thresholds a site's frost curves are read at, 0 C and -2.2 C, which are 32 F and 28 F.
/// A site carries one curve for each, in this order
pub const FROST_THRESHOLDS_C: [f64; 2] = [0.0, -2.2];

/// Each day's lowest, highest and mean hourly temperature, 365 of each, as the TypeScript's three
/// `Float32Array`s hold them. A day no hour reached keeps a minimum of infinity, a maximum of
/// minus infinity and a mean of 0
#[derive(Debug, Clone, PartialEq)]
pub struct DailyTemperature {
    pub min_c: Vec<f32>,
    pub max_c: Vec<f32>,
    pub mean_c: Vec<f32>,
}

/// The year's hours folded into its 365 days. The extremes are hours as stored. The mean adds
/// each hour's 24th to the stored mean and stores the sum in `f32`, so it rounds at every hour as
/// the TypeScript's store does. A series longer than 8760 hours adds its extra hours to the last
/// day, whose mean then counts them all over 24
pub fn daily_temperature(weather: &WeatherYear) -> DailyTemperature {
    let mut min_c = vec![f32::INFINITY; DAYS];
    let mut max_c = vec![f32::NEG_INFINITY; DAYS];
    let mut mean_c = vec![0.0_f32; DAYS];
    for (hour, &stored) in weather.dry_bulb_c.iter().enumerate() {
        let day = (hour / HOURS_PER_DAY).min(DAYS - 1);
        let value = f64::from(stored);
        if value < f64::from(min_c[day]) {
            min_c[day] = stored;
        }
        if value > f64::from(max_c[day]) {
            max_c[day] = stored;
        }
        mean_c[day] = (f64::from(mean_c[day]) + value / HOURS_PER_DAY as f64) as f32;
    }
    DailyTemperature {
        min_c,
        max_c,
        mean_c,
    }
}

/// One day's growing degree-days. The minimum and maximum are each raised to the base, the
/// maximum is first held to the upper cutoff where there is one, and the day counts the mean of
/// the two less the base, never below 0
pub fn gdd_day(min_c: f64, max_c: f64, base_c: f64, upper_cutoff_c: Option<f64>) -> f64 {
    let capped_max = upper_cutoff_c.map_or(max_c, |cutoff| math_min(max_c, cutoff));
    let clipped_min = math_max(min_c, base_c);
    let clipped_max = math_max(capped_max, base_c);
    math_max((clipped_min + clipped_max) / 2.0 - base_c, 0.0)
}

/// The year's degree-days summed day by day, so day index `d` holds the total of days 0 to `d`.
/// The running total is a double and each day's total is stored in `f32`, as the TypeScript's
/// curve is a `Float32Array`
pub fn accumulated_gdd_curve(
    weather: &WeatherYear,
    base_c: f64,
    upper_cutoff_c: Option<f64>,
) -> Vec<f32> {
    let daily = daily_temperature(weather);
    let mut total = 0.0;
    (0..DAYS)
        .map(|day| {
            total += gdd_day(
                at(&daily.min_c, day),
                at(&daily.max_c, day),
                base_c,
                upper_cutoff_c,
            );
            total as f32
        })
        .collect()
}

/// The degree-days a curve gathers from `start_day` through `end_day`, one-based days of the
/// year, read off the stored `f32` totals. Wrap-aware: a southern-hemisphere season runs from
/// spring in one year to autumn in the next. A day number whose index names no element reads 0,
/// as `at` does, so an end day of 0 reads 0
fn between(curve: &[f32], start_day: f64, end_day: f64) -> f64 {
    let from = at_index(curve, math_max(start_day, 1.0) - 1.0);
    let to = at_index(curve, math_min(end_day, YEAR_DAYS) - 1.0);
    let total = at_index(curve, YEAR_DAYS - 1.0);
    math_max(
        if end_day >= start_day {
            to - from
        } else {
            total - from + to
        },
        0.0,
    )
}

/// The degree-days of the season between the last spring freeze and the first fall freeze at each
/// percentile, on two bases: 4.4 C with no cap, and 10 C with the maximum held to 30 C. The climate
/// gate of Decision Record 10 holds an annual's degree-days to maturity against whichever base
/// sits nearer the crop's own
pub fn season_gdd(weather: &WeatherYear, frost: &FrostExceedanceCurve) -> ByPercentile<SeasonGdd> {
    let curve_4c = accumulated_gdd_curve(weather, 4.4, None);
    let curve_10c = accumulated_gdd_curve(weather, 10.0, Some(30.0));
    by_percentile(|percentile| {
        let start = *frost.last_spring_freeze.at(percentile);
        let end = *frost.first_fall_freeze.at(percentile);
        SeasonGdd {
            base_4c: between(&curve_4c, start, end),
            base_10c: between(&curve_10c, start, end),
        }
    })
}

/// The hours inside the chilling band, from 0 C to `CHILL_CEILING_C` with both edges counted.
/// Each hour is an `f32` compared as a double, so an hour stored as 7.2 counts, since 7.2 stores
/// as 7.1999998
pub fn chilling_hours(hourly_temp_c: &[f32]) -> f64 {
    hourly_temp_c
        .iter()
        .filter(|&&stored| (0.0..=CHILL_CEILING_C).contains(&f64::from(stored)))
        .count() as f64
}

/// One hour's weight in the Utah model of Richardson, Seeley and Walker 1974 (HortScience
/// 9:331-332): 0 up to 1.4 C, a half up to 2.4 C, 1 up to 9.1 C, a half up to 12.4 C, 0 up to
/// 15.9 C, minus a half up to 18 C and minus 1 above it. Each band holds its upper edge
fn utah_weight(temperature: f64) -> f64 {
    if temperature <= 1.4 {
        0.0
    } else if temperature <= 2.4 {
        0.5
    } else if temperature <= 9.1 {
        1.0
    } else if temperature <= 12.4 {
        0.5
    } else if temperature <= 15.9 {
        0.0
    } else if temperature <= 18.0 {
        -0.5
    } else {
        -1.0
    }
}

/// The hours' Utah chill units (Richardson, Seeley and Walker 1974), each hour weighted by its
/// band and the weights summed in order. Warm hours weigh negative, so a warm spell takes chill
/// back
pub fn utah_chill_units(hourly_temp_c: &[f32]) -> f64 {
    hourly_temp_c
        .iter()
        .fold(0.0, |total, &stored| total + utah_weight(f64::from(stored)))
}

/// The Dynamic model's activation energy of precursor formation, as E/R in kelvin. This constant
/// and the five after it are the model's as fitted for peach by Fishman, Erez and Couvillon 1987
/// (J. Theor. Biol. 126:309-321) and restated by Erez, Fishman, Linsley-Noakes and Allan 1990
/// (Acta Hortic. 276:165-174)
pub const DYNAMIC_E0: f64 = 4153.5;

/// The activation energy of precursor destruction, as E/R in kelvin
pub const DYNAMIC_E1: f64 = 12888.8;

/// The pre-exponential factor of formation, per hour
pub const DYNAMIC_A0: f64 = 139_500.0;

/// The pre-exponential factor of destruction, per hour
pub const DYNAMIC_A1: f64 = 2.567e18;

/// The slope of the cooperative transition at its midpoint
pub const DYNAMIC_SLOPE: f64 = 1.6;

/// The midpoint temperature of that transition, in kelvin
pub const DYNAMIC_THETA_M: f64 = 277.0;

/// The hours' Chill Portions by the Dynamic model of Fishman, Erez and Couvillon 1987 (J. Theor.
/// Biol. 124:473-483).
///
/// Chill is a two-step process. Cold forms a thermally labile precursor at an Arrhenius rate
/// k0 = A0 exp(-E0/T) and warmth destroys it at k1 = A1 exp(-E1/T), so over one hour at
/// temperature T the precursor x relaxes toward its steady state xs = k0/k1:
/// x' = xs - (xs - x) exp(-k1). When x reaches the critical level, 1 on the model's scale, a
/// fraction of it moves irreversibly into a stable product. That fraction is the equilibrium of
/// a two-state cooperative transition, K/(1 + K) with ln K = slope * theta_m * (T - theta_m) / T,
/// and the sum of what moves over is the Chill Portions. T is the hour's temperature plus 273.
/// The precursor starts at 0 on the first hour and each later hour relaxes it, so the first
/// hour's own temperature is never read.
///
/// Never convert the result to Chilling Hours or Utah units: Luedeling and Brown 2011 measured
/// CH/CP spanning 0 to 34 across global sites
pub fn dynamic_chill_portions(hourly_temp_c: &[f32]) -> f64 {
    let steady_state_scale = DYNAMIC_A0 / DYNAMIC_A1;
    let energy_gap = DYNAMIC_E1 - DYNAMIC_E0;
    let mut precursor = 0.0;
    let mut portions = 0.0;
    for &stored in hourly_temp_c.iter().skip(1) {
        let kelvin = f64::from(stored) + 273.0;
        let steady_state = steady_state_scale * (energy_gap / kelvin).exp();
        let destruction = DYNAMIC_A1 * (-DYNAMIC_E1 / kelvin).exp();
        let transition =
            ((DYNAMIC_SLOPE * DYNAMIC_THETA_M * (kelvin - DYNAMIC_THETA_M)) / kelvin).exp();
        let fraction = transition / (1.0 + transition);
        precursor = steady_state - (steady_state - precursor) * (-destruction).exp();
        if precursor >= 1.0 {
            let portion = precursor * fraction;
            portions += portion;
            precursor -= portion;
        }
    }
    portions
}

/// `mean` from `src/data/util.ts`: the sum folded from +0.0 in order over the count, or 0 for no
/// values
fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
    if count == 0 {
        0.0
    } else {
        sum / f64::from(count)
    }
}

/// Stored values read as the doubles a `Float32Array` element reads as
fn widened(values: &[f32]) -> impl Iterator<Item = f64> + '_ {
    values.iter().map(|&value| f64::from(value))
}

/// Whether the year's temperatures put it north of the equator: the mean of the daily means from
/// June 1 to August 31 (day indices 151 to 242) at or above their mean over December, January and
/// February (0 to 58 and 334 to 364). A year with no warmer half reads north
pub fn is_northern_hemisphere(weather: &WeatherYear) -> bool {
    let daily = daily_temperature(weather);
    let boreal = mean(widened(&daily.mean_c[151..243]));
    let austral = mean(widened(&daily.mean_c[0..59]).chain(widened(&daily.mean_c[334..DAYS])));
    boreal >= austral
}

/// A chill season's first and last day of the year, both counted. A season whose end comes
/// before its start runs past December into the next year
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChillSeason {
    pub start: u32,
    pub end: u32,
}

/// November 1 through February 28
pub const CHILL_SEASON_NORTH: ChillSeason = ChillSeason {
    start: 305,
    end: 59,
};

/// May 1 through August 31
pub const CHILL_SEASON_SOUTH: ChillSeason = ChillSeason {
    start: 121,
    end: 243,
};

/// The season's hours in order, copied out of the year as a `Float32Array` copies them, past
/// December and on from January 1 where the season wraps. An hour past the end of the series
/// reads 0
fn hours_between(weather: &WeatherYear, season: ChillSeason) -> Vec<f32> {
    let mut out = Vec::new();
    let mut push = |from_day: u32, to_day: u32| {
        for day in from_day..=to_day {
            for hour in 0..HOURS_PER_DAY {
                let index = (day as usize - 1) * HOURS_PER_DAY + hour;
                out.push(weather.dry_bulb_c.get(index).copied().unwrap_or(0.0));
            }
        }
    };
    if season.end < season.start {
        push(season.start, DAYS_PER_YEAR);
        push(1, season.end);
    } else {
        push(season.start, season.end);
    }
    out
}

/// The year's chill in all three metrics over the chill season of the hemisphere its
/// temperatures name (`is_northern_hemisphere`). Decision Record 10 keeps the three apart
pub fn chill_accumulation(weather: &WeatherYear) -> ChillAccumulation {
    let season = if is_northern_hemisphere(weather) {
        CHILL_SEASON_NORTH
    } else {
        CHILL_SEASON_SOUTH
    };
    let hourly = hours_between(weather, season);
    ChillAccumulation {
        chilling_hours: chilling_hours(&hourly),
        utah_chill_units: utah_chill_units(&hourly),
        dynamic_chill_portions: dynamic_chill_portions(&hourly),
        season_start: f64::from(season.start),
        season_end: f64::from(season.end),
    }
}

/// The days whose warmest hour reaches `threshold_c`, the threshold itself included
pub fn heat_days_above(weather: &WeatherYear, threshold_c: f64) -> u32 {
    daily_temperature(weather)
        .max_c
        .iter()
        .filter(|&&max| f64::from(max) >= threshold_c)
        .count() as u32
}

/// One year's last spring or first fall frost, or the half-year's sentinel day where it had none
#[derive(Debug, Clone, Copy)]
struct FrostDay {
    day: u32,
    frost: bool,
}

/// `pick`: the record at `quantile` of a sorted list, its index rounded as `Math.round` rounds
/// and held to the list, or `None` for an empty list
fn pick(sorted: &[FrostDay], quantile: f64) -> Option<FrostDay> {
    let last = sorted.len().checked_sub(1)? as f64;
    let index = math_min(last, math_max(0.0, math_round(quantile * last)));
    sorted.get(index as usize).copied()
}

/// What one percentile of a frost curve reads
#[derive(Debug, Clone, Copy)]
struct PercentileReading {
    last_spring_freeze: f64,
    first_fall_freeze: f64,
    frost_free_days: f64,
    frost_free: bool,
}

/// A `ByPercentile` filled from each percentile of `EXCEEDANCE_PERCENTILES` in turn
fn by_percentile<T>(value: impl Fn(ExceedancePercentile) -> T) -> ByPercentile<T> {
    let [p10, p20, p30, p40, p50] = EXCEEDANCE_PERCENTILES.map(value);
    ByPercentile {
        p10,
        p20,
        p30,
        p40,
        p50,
    }
}

/// The empirical exceedance curve of a stack of yearly daily-minimum series, where `years[y][d]`
/// is the daily minimum on day index `d` of year `y`. South of the equator each year is read
/// rotated by half a turn, 182 days, so that winter sits at the boundary and the spring and
/// autumn freezes keep their seasonal meaning.
///
/// A year's last spring frost is the latest day of the first 182 at or below the threshold, and
/// its first fall frost the earliest day of the rest. A half-year with no frost keeps its
/// sentinel, the first or last day of the rotated year, so the pick has a day number to sort on.
/// The spring days sort with a sentinel before a frost on the same day and the fall days with it
/// after, so a sentinel is the earliest spring and the latest fall. A 10 percent exceedance date is
/// late in spring and early in fall, the conservative pair. A percentile whose pick lands on both
/// sentinels is marked `frost_free`, with the whole year as its frost-free days. An empty stack
/// names day 0 for both freezes.
///
/// A site's own curves read thirty years of daily minima from the weather source of Decision
/// Record 9, and a season's curves read its one year (Decision Record 14.1)
pub fn frost_exceedance_curve(
    years: &[Vec<f32>],
    threshold_c: f64,
    southern_hemisphere: bool,
) -> FrostExceedanceCurve {
    let mid_year = DAYS / 2;
    let shift = if southern_hemisphere { mid_year } else { 0 };
    let day_of = |index: usize| ((index + shift) % DAYS + 1) as u32;
    // the frost found on a rotated day index, or the sentinel's day where the half had none
    let frost_day = |found: Option<usize>, sentinel: usize| match found {
        Some(index) => FrostDay {
            day: day_of(index),
            frost: true,
        },
        None => FrostDay {
            day: day_of(sentinel),
            frost: false,
        },
    };
    let mut springs = Vec::with_capacity(years.len());
    let mut falls = Vec::with_capacity(years.len());
    let mut frost_years = 0;
    for year in years {
        let freezes = |index: usize| at(year, (index + shift) % DAYS) <= threshold_c;
        let last_spring = frost_day((0..mid_year).rfind(|&index| freezes(index)), 0);
        let first_fall = frost_day((mid_year..DAYS).find(|&index| freezes(index)), DAYS - 1);
        if last_spring.frost || first_fall.frost {
            frost_years += 1;
        }
        springs.push(last_spring);
        falls.push(first_fall);
    }
    springs.sort_by(|a, b| a.day.cmp(&b.day).then(a.frost.cmp(&b.frost)));
    falls.sort_by(|a, b| a.day.cmp(&b.day).then(b.frost.cmp(&a.frost)));

    let readings = by_percentile(|percentile| {
        let conservative = 1.0 - f64::from(u8::from(percentile)) / 100.0;
        let spring = pick(&springs, conservative);
        let fall = pick(&falls, 1.0 - conservative);
        let frost_free = matches!(
            (spring, fall),
            (Some(spring), Some(fall)) if !spring.frost && !fall.frost
        );
        let last_spring_freeze = spring.map_or(0.0, |spring| f64::from(spring.day));
        let first_fall_freeze = fall.map_or(0.0, |fall| f64::from(fall.day));
        PercentileReading {
            last_spring_freeze,
            first_fall_freeze,
            frost_free_days: if frost_free {
                YEAR_DAYS
            } else {
                forward_days(last_spring_freeze, first_fall_freeze)
            },
            frost_free,
        }
    });
    FrostExceedanceCurve {
        threshold_c,
        last_spring_freeze: by_percentile(|percentile| readings.at(percentile).last_spring_freeze),
        first_fall_freeze: by_percentile(|percentile| readings.at(percentile).first_fall_freeze),
        frost_free_days: by_percentile(|percentile| readings.at(percentile).frost_free_days),
        frost_free: by_percentile(|percentile| readings.at(percentile).frost_free),
        frost_years,
    }
}
