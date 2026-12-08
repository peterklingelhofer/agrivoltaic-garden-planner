//! How much of the ground is under snow, and the albedo of that ground, which the PV chain blends
//! in hour by hour.
//!
//! Snow is the brightest surface a garden ever has, and the rear side of a bifacial module sees
//! the ground and little else, so a chain that held the ground at one albedo for all 8,760 hours
//! would understate the modeled year at a site with real winters, by around three percent at
//! Amherst. That snow is seasonal and dominates monthly ground reflectivity where it falls is the
//! result Thevenard and Haddad 2006 set out for building simulation.
//!
//! `ground_snow_cover` and `snow_cover_series` port `src/sim/snow.ts`. The TypeScript stays,
//! because the renderer draws the winter ground with it, which makes this one of the dual modules,
//! and `src/sim/rust-geometry-parity.test.ts` is where a check of the pair would go. The browser's
//! chain still receives each hour's fraction through `agv_annual_chain`, and a native caller reads
//! `snow_cover_series`.
//!
//! It's a smooth seasonal weighting between two surfaces the site plausibly has, read off monthly
//! normals, so it knows nothing about a particular winter, about melt and refreeze, about drifting,
//! or about snow that settles on the modules. The loss stack's own `snow` component is the term
//! for covered modules, and it's zero

use crate::time::utc_civil;

/// Old settled snow: a seasonal weighting off monthly normals describes how the snowpack lies
/// after it has had days to settle
pub const SNOW_ALBEDO: f64 = 0.7;

const DAYS_PER_YEAR: f64 = 365.0;
const MILLIS_PER_DAY: f64 = 86_400_000.0;

/// Below `SNOW_FULL_C` as a monthly mean the ground is covered, above `SNOW_NONE_C` it's bare,
/// and between the two it's partly covered. The bare end sits above freezing, because a monthly
/// mean of zero still has thaw in it
const SNOW_FULL_C: f64 = -3.0;
const SNOW_NONE_C: f64 = 2.0;

/// A month too dry to hold a cover, in monthly precipitation, and one wet enough for a full one.
/// Continental interiors run cold and dry, and deep snow on ground that gets 8 mm in January would
/// be a prettier lie
const SNOW_DRY_MM: f64 = 12.0;
const SNOW_WET_MM: f64 = 35.0;

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// The albedo of ground that is `snow_cover` covered, between the chosen cover and snow.
///
/// Each language has its own copy: the PV chain calls this one and the renderer calls
/// TypeScript's `albedoUnderSnow`, so the ground the camera shows and the ground the model
/// bounces light off can't disagree about how white it is today
pub fn albedo_under_snow(cover_albedo: f64, snow_cover: f64) -> f64 {
    cover_albedo + (SNOW_ALBEDO - cover_albedo) * clamp01(snow_cover)
}

/// Into `[0, 365)`, written as the TypeScript's `((days % 365) + 365) % 365`, which `rem_euclid`
/// isn't for a tiny negative input
fn wrap_days(days: f64) -> f64 {
    ((days % DAYS_PER_YEAR) + DAYS_PER_YEAR) % DAYS_PER_YEAR
}

/// Linear between two monthly normals, so the year crosses a season smoothly. A list that isn't
/// twelve months long reads NaN
fn monthly_at(monthly: &[f64], day_of_year: f64) -> f64 {
    if monthly.len() != 12 {
        return f64::NAN;
    }
    let position = (wrap_days(day_of_year - 1.0) / DAYS_PER_YEAR) * 12.0 - 0.5;
    let low = position.floor();
    let fraction = position - low;
    // `low` runs from -1 to 11, so the wrapped index is a whole month. A NaN day casts to 0 and
    // the NaN fraction carries through, as the TypeScript's `undefined` read does
    let at = |index: f64| monthly[(((index % 12.0) + 12.0) % 12.0) as usize];
    at(low) * (1.0 - fraction) + at(low + 1.0) * fraction
}

/// How covered the ground is on a one-based day of the year, from the site's monthly normals,
/// January first.
///
/// Temperature sets whether a cover survives and precipitation sets whether there's one to
/// survive, because those are the two questions a monthly normal can answer. A month at -3 C or
/// below reads fully covered where it's also wet enough, and one at +2 C or above reads bare.
///
/// A site with no normals gets 0, so a garden with no resolved site gets summer ground and its
/// unmodified cover albedo
pub fn ground_snow_cover(
    monthly_mean_temp_c: &[f64],
    monthly_precip_mm: &[f64],
    day_of_year: f64,
) -> f64 {
    let temperature = monthly_at(monthly_mean_temp_c, day_of_year);
    let precipitation = monthly_at(monthly_precip_mm, day_of_year);
    if !temperature.is_finite() || !precipitation.is_finite() {
        return 0.0;
    }
    let cold = clamp01((SNOW_NONE_C - temperature) / (SNOW_NONE_C - SNOW_FULL_C));
    let wet = clamp01((precipitation - SNOW_DRY_MM) / (SNOW_WET_MM - SNOW_DRY_MM));
    cold * wet
}

/// `Date.UTC(year, 0, 1)`: midnight UTC on 1 January, from Howard Hinnant's `days_from_civil`,
/// the inverse of the `civil_from_days` behind `time::utc_civil`
fn utc_year_start_millis(year: i64) -> f64 {
    // the algorithm's year starts in March, so January belongs to the year before
    let year = year - 1;
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    // 306 is the day of that March-based year on which 1 January falls
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + 306;
    (era * 146_097 + day_of_era - 719_468) as f64 * MILLIS_PER_DAY
}

/// `dayOfYearUtc`: the one-based day of the UTC calendar year an instant falls on
fn day_of_year_utc(millis: f64) -> f64 {
    let (year, _, _) = utc_civil(millis);
    ((millis - utc_year_start_millis(year)) / MILLIS_PER_DAY).floor() + 1.0
}

/// One snow fraction per hour of the year, on the timestamps the weather itself carries, narrowed
/// to `f32` as the TypeScript's `Float32Array` stores it.
///
/// The TypeScript caches a value per day, to spare 8,760 `Date` constructions. Here a civil date
/// is a dozen integer operations and the value depends on the day alone, so every hour is computed
/// directly and lands on the figure the cache would have returned
pub fn snow_cover_series(
    monthly_mean_temp_c: &[f64],
    monthly_precip_mm: &[f64],
    utc_millis: &[f64],
) -> Vec<f32> {
    utc_millis
        .iter()
        .map(|&millis| {
            ground_snow_cover(
                monthly_mean_temp_c,
                monthly_precip_mm,
                day_of_year_utc(millis),
            ) as f32
        })
        .collect()
}

/// `src/sim/snow.test.ts`, case for case, and the calendar arithmetic under the hourly series
#[cfg(test)]
mod tests {
    use super::*;

    const COLD_WET: [f64; 12] = [
        -6.0, -5.0, 0.0, 6.0, 12.0, 17.0, 20.0, 19.0, 15.0, 9.0, 3.0, -3.0,
    ];
    const WET: [f64; 12] = [60.0; 12];

    /// `Date.UTC(2021, 0, 1)`
    const START_2021: f64 = 1_609_459_200_000.0;

    /// Hourly instants from the start of 2021, as the TypeScript's `hours(count)` builds them
    fn hours(count: usize) -> Vec<f64> {
        (0..count)
            .map(|i| START_2021 + i as f64 * 3_600_000.0)
            .collect()
    }

    #[test]
    fn covers_a_cold_wet_month_and_leaves_a_warm_one_bare() {
        assert!(ground_snow_cover(&COLD_WET, &WET, 15.0) > 0.9);
        assert_eq!(ground_snow_cover(&COLD_WET, &WET, 196.0), 0.0);
    }

    #[test]
    fn crosses_the_seasons_smoothly() {
        let march = ground_snow_cover(&COLD_WET, &WET, 70.0);
        let april = ground_snow_cover(&COLD_WET, &WET, 105.0);
        assert!(march > april, "{march} isn't above {april}");
        // and it's continuous: a day either side of a month boundary is only a small step
        let step =
            ground_snow_cover(&COLD_WET, &WET, 59.0) - ground_snow_cover(&COLD_WET, &WET, 61.0);
        assert!(step.abs() < 0.1, "a step of {step}");
    }

    /// There's nothing to lie there
    #[test]
    fn leaves_a_cold_dry_winter_bare() {
        assert_eq!(ground_snow_cover(&COLD_WET, &[6.0; 12], 15.0), 0.0);
    }

    /// Worked by hand on flat normals, where the cover is `(2 - t) / 5` times `(p - 12) / 23`,
    /// each clamped to 0 to 1, and on a December and January that differ, where 1 January sits
    /// halfway between them and the middle of January on January's own figure
    #[test]
    fn pins_the_four_thresholds_and_the_mid_month_anchor() {
        let flat = |t: f64, p: f64| ground_snow_cover(&[t; 12], &[p; 12], 40.0);
        let close = |actual: f64, expected: f64| {
            assert!(
                (actual - expected).abs() < 1e-12,
                "{actual} isn't {expected}"
            );
        };
        close(flat(-3.0, 35.0), 1.0);
        close(flat(-0.5, 60.0), 0.5);
        close(flat(-10.0, 23.5), 0.5);
        close(flat(-0.5, 23.5), 0.25);
        close(flat(2.0, 60.0), 0.0);
        close(flat(-10.0, 12.0), 0.0);

        let mut temperature = [10.0; 12];
        temperature[0] = 0.0;
        temperature[11] = -2.0;
        close(ground_snow_cover(&temperature, &WET, 1.0), 0.6);
        close(
            ground_snow_cover(&temperature, &WET, 1.0 + 365.0 / 24.0),
            0.4,
        );
    }

    #[test]
    fn draws_summer_when_the_site_has_no_normals_to_read() {
        assert_eq!(ground_snow_cover(&[], &[], 15.0), 0.0);
        assert_eq!(ground_snow_cover(&[1.0, 2.0], &[3.0, 4.0], 15.0), 0.0);
    }

    #[test]
    fn is_one_value_per_hour_on_the_timestamps_it_is_given() {
        assert_eq!(snow_cover_series(&COLD_WET, &WET, &hours(8760)).len(), 8760);
    }

    #[test]
    fn is_white_in_january_and_bare_in_july_at_the_same_site() {
        let cover = snow_cover_series(&COLD_WET, &WET, &hours(8760));
        assert!(cover[24 * 14] > 0.9, "January reads {}", cover[24 * 14]);
        assert_eq!(cover[24 * 195], 0.0);
    }

    /// Deep winter and high summer both saturate, so the day this checks is a thawing one in
    /// March: the flat stretch has to be a day wide and no wider, and a series that recomputed per
    /// hour on the wrong day or cached per year would fail on one side or the other
    #[test]
    fn holds_one_value_across_a_whole_day_and_moves_on_a_day_that_is_moving() {
        let cover = snow_cover_series(&COLD_WET, &WET, &hours(8760));
        let noon = 24 * 69 + 12;
        for (hour, value) in cover.iter().enumerate().take(24 * 70).skip(24 * 69) {
            assert_eq!(*value, cover[noon], "hour {hour}");
        }
        assert_ne!(cover[24 * 70], cover[noon]);
    }

    /// Each hour holds its day's value narrowed to `f32`, and the day comes off the instant, never
    /// off the hour's place in the series
    #[test]
    fn reads_the_day_off_each_timestamp() {
        let cover = snow_cover_series(&COLD_WET, &WET, &hours(8760));
        assert_eq!(
            cover[24 * 69],
            ground_snow_cover(&COLD_WET, &WET, 70.0) as f32
        );
        let reversed: Vec<f64> = hours(8760).into_iter().rev().collect();
        let backward = snow_cover_series(&COLD_WET, &WET, &reversed);
        assert_eq!(backward[8759 - 24 * 69], cover[24 * 69]);
    }

    /// Midnight on 1 January as `Date.UTC` answers it, across a leap century and before the epoch
    #[test]
    fn finds_the_start_of_each_utc_year() {
        assert_eq!(utc_year_start_millis(1970), 0.0);
        assert_eq!(utc_year_start_millis(1969), -31_536_000_000.0);
        assert_eq!(utc_year_start_millis(2000), 946_684_800_000.0);
        assert_eq!(utc_year_start_millis(2021), START_2021);
        assert_eq!(utc_year_start_millis(2024), 1_704_067_200_000.0);
        assert_eq!(utc_year_start_millis(2100), 4_102_444_800_000.0);
    }

    #[test]
    fn counts_the_day_of_the_year_from_one() {
        assert_eq!(day_of_year_utc(START_2021), 1.0);
        assert_eq!(day_of_year_utc(START_2021 + 86_399_999.0), 1.0);
        assert_eq!(day_of_year_utc(START_2021 + 86_400_000.0), 2.0);
        // the last hour of a common year and of a leap one
        assert_eq!(day_of_year_utc(1_640_991_600_000.0), 365.0);
        assert_eq!(day_of_year_utc(1_735_686_000_000.0), 366.0);
        assert_eq!(day_of_year_utc(1_735_689_600_000.0), 1.0);
    }
}
