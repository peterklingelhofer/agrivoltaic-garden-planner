//! Day length and the Growing Season Index, from `src/sim/phenology.ts`.
//!
//! Which months a drawn deciduous tree is in leaf comes from the Growing Season Index of Jolly,
//! Nemani and Running 2005 ("A generalized, bioclimatic index to predict foliar phenology in
//! response to climate", Global Change Biology 11(4): 619-632), as Decision Record 26 sets out.
//! Three daily indicators each run 0 to 1 between a floor and a ceiling, and their product goes
//! through a 21-day moving mean. Four choices on top of the paper's rule are this app's. The mean
//! is centered, ten days either side of each day and wrapping past the year's end, so the rule
//! carries no added lag. A month counts as in leaf when the mean on its 15th day passes 0.5,
//! because the bake that reads this accumulates by whole months. The day length behind the
//! photoperiod indicator is the sunrise-hour-angle formula on Spencer's 1971 declination. A drawn
//! tree holds the vapor-pressure-deficit indicator at 1. The paper took dry air as a surrogate for
//! soil water that natural vegetation can't reach, and a garden tree stands where the beds are
//! watered. On a real year at Seville the full index read it bare in July and August, the months
//! its shade matters most

use std::f64::consts::PI;

use super::year::{at, DAYS_PER_YEAR, MONTH_START_DAY, YEAR_DAYS};
use crate::types::Site;
use crate::water::{saturation_vapor_pressure_kpa, HourlySeries};

/// The daily minimum temperature at and below which the paper's first indicator is 0. It's 1 at
/// and above `GSI_TMIN_MAX_C`, linear between
pub const GSI_TMIN_MIN_C: f64 = -2.0;
/// The daily minimum temperature at and above which the first indicator is 1
pub const GSI_TMIN_MAX_C: f64 = 5.0;
/// The daily vapor pressure deficit at and below which the paper's second indicator is 1, moist
/// air. It's 0 at and above `GSI_VPD_MAX_PA`, dry air, linear between
pub const GSI_VPD_MIN_PA: f64 = 900.0;
/// The deficit at and above which the second indicator is 0
pub const GSI_VPD_MAX_PA: f64 = 4100.0;
/// The day length at and below which the paper's third indicator is 0. It's 1 at and above
/// `GSI_PHOTOPERIOD_MAX_H`, linear between
pub const GSI_PHOTOPERIOD_MIN_H: f64 = 10.0;
/// The day length at and above which the third indicator is 1
pub const GSI_PHOTOPERIOD_MAX_H: f64 = 11.0;
/// The width in days of the moving mean the paper smooths the daily index with
pub const GSI_WINDOW_DAYS: u32 = 21;
/// The smoothed index that leaf onset and leaf fall cross
pub const GSI_LEAF_ON: f64 = 0.5;

const DAYS: usize = DAYS_PER_YEAR as usize;
const MINUTES_PER_HOUR: i64 = 60;
const MINUTES_PER_DAY: i64 = MINUTES_PER_HOUR * 24;
const KPA_TO_PA: f64 = 1000.0;
/// `DEG_TO_RAD` and `RAD_TO_DEG` of `src/sim/math.ts`, as the TypeScript writes them. They're the
/// quotients `f64::to_radians` and `f64::to_degrees` multiply by, written out so the port reads as
/// the TypeScript does
const DEG_TO_RAD: f64 = PI / 180.0;
const RAD_TO_DEG: f64 = 180.0 / PI;

/// 0 at or below the floor, 1 at or above the ceiling, linear between. `f64::clamp` stands for
/// the `clamp` of `src/sim/math.ts`, `Math.min(Math.max(value, low), high)`. Both pass a NaN
/// through, and they part only on a negative zero, which this quotient can't be while the floor
/// isn't zero
fn ramp_up(value: f64, floor: f64, ceiling: f64) -> f64 {
    ((value - floor) / (ceiling - floor)).clamp(0.0, 1.0)
}

/// 1 at or below the floor, 0 at or above the ceiling, linear between
fn ramp_down(value: f64, floor: f64, ceiling: f64) -> f64 {
    (1.0 - (value - floor) / (ceiling - floor)).clamp(0.0, 1.0)
}

/// The sun's declination in radians from the year angle, the Fourier series of Spencer 1971
/// ("Fourier series representation of the position of the sun", Search 2(5): 172), fitted to the
/// 1950 almanac. The year angle is 2π times the zero-based day over 365. Spencer: "This series
/// estimates D with a maximum error of 0.0006 radians (<3')". The planner's solar geometry runs
/// NREL's SPA, which `agv-sim` carries, and the SPA needs a real instant. A typical year has only
/// days, so the index reads this series by day of year, as its TypeScript does.
///
/// An optimized build for an Apple target merges the sine and cosine of one angle into a single
/// `__sincos_stret` call, whose sine can sit an ulp from the separate call JavaScript makes. That
/// moved this result by one ulp on 1 of 367 days tried. A debug build matched Bun on all of them
pub fn spencer_declination(year_angle: f64) -> f64 {
    0.006918 - 0.399912 * year_angle.cos() + 0.070257 * year_angle.sin()
        - 0.006758 * (2.0 * year_angle).cos()
        + 0.000907 * (2.0 * year_angle).sin()
        - 0.002697 * (3.0 * year_angle).cos()
        + 0.00148 * (3.0 * year_angle).sin()
}

/// Hours of daylight at this latitude on this day of year (1 to 365): the standard
/// sunrise-hour-angle formula on `spencer_declination`, 24 where the sun never sets that day and 0
/// where it never rises. It's the geometric day, the sun's center on a flat horizon with no
/// refraction, which FAO-56's equation 34 and Table 2.7 also give. An almanac's sunrise-to-sunset
/// figure is longer, because it counts from the disc's upper edge and adds refraction
pub fn day_length_hours(latitude_deg: f64, day_of_year: f64) -> f64 {
    let year_angle = (2.0 * PI * (day_of_year - 1.0)) / YEAR_DAYS;
    let declination = spencer_declination(year_angle);
    let argument = -(latitude_deg * DEG_TO_RAD).tan() * declination.tan();
    if argument <= -1.0 {
        return 24.0;
    }
    if argument >= 1.0 {
        return 0.0;
    }
    (2.0 / 15.0) * (argument.acos() * RAD_TO_DEG)
}

struct DailyStats {
    t_min_c: [f64; DAYS],
    t_mean_c: [f64; DAYS],
    dew_mean_c: [f64; DAYS],
}

/// One pass over the series' hours, each bucketed to its local day the way `dailyStatsFor` does
/// it and `daily_weather_from_tmy` does it in the water module, since the two are sibling daily
/// aggregates off one hourly series. Hour 0 is 00:00 UTC on 1 January, an hour's day is the floor
/// of its local minute over a day's minutes, and the year wraps, so an hour before the first
/// local midnight belongs to the last day. A day no hour reached reads a 0 C minimum.
///
/// `f64::min` drops a NaN where `Math.min` keeps it, so an hour reading NaN would leave the
/// TypeScript's day at a 0 C minimum and this one at the other hours' least. A series that
/// crosses as JSON holds no NaN, and the water module makes the same choice
fn daily_stats_for(weather: &HourlySeries) -> DailyStats {
    let mut t_min_c = [f64::INFINITY; DAYS];
    let mut temp_sum = [0.0; DAYS];
    let mut dew_sum = [0.0; DAYS];
    let mut counts = [0.0_f64; DAYS];

    for (hour, &temperature) in weather.dry_bulb_c.iter().enumerate() {
        // the TypeScript's floor-then-wrap on the same whole minutes, in integers
        let offset = weather.offset_minutes.get(hour).copied().unwrap_or(0);
        let local_minutes = hour as i64 * MINUTES_PER_HOUR + i64::from(offset);
        let day = local_minutes
            .div_euclid(MINUTES_PER_DAY)
            .rem_euclid(DAYS as i64) as usize;
        let temp = f64::from(temperature);
        t_min_c[day] = t_min_c[day].min(temp);
        temp_sum[day] += temp;
        dew_sum[day] += weather
            .dew_point_c
            .get(hour)
            .copied()
            .map_or(0.0, f64::from);
        counts[day] += 1.0;
    }

    let mut t_mean_c = [0.0; DAYS];
    let mut dew_mean_c = [0.0; DAYS];
    for day in 0..DAYS {
        let samples = counts[day].max(1.0);
        t_mean_c[day] = temp_sum[day] / samples;
        dew_mean_c[day] = dew_sum[day] / samples;
        if !t_min_c[day].is_finite() {
            t_min_c[day] = 0.0;
        }
    }
    DailyStats {
        t_min_c,
        t_mean_c,
        dew_mean_c,
    }
}

/// The Growing Season Index for every local day of the year, index 0 for 1 January: the centered
/// 21-day mean of the three indicators' product, wrapping past the year's end so every day gets a
/// full window. `watered` holds the deficit indicator at 1, the reading a drawn tree takes. Each
/// window sums from ten days back to ten days on, in that order, as the TypeScript's loop does
pub fn growing_season_index(series: &HourlySeries, latitude_deg: f64, watered: bool) -> Vec<f64> {
    let stats = daily_stats_for(series);
    let mut daily = [0.0; DAYS];
    for (day, value) in daily.iter_mut().enumerate() {
        let i_tmin = ramp_up(stats.t_min_c[day], GSI_TMIN_MIN_C, GSI_TMIN_MAX_C);
        let i_vpd = if watered {
            1.0
        } else {
            let vpd_pa = (saturation_vapor_pressure_kpa(stats.t_mean_c[day])
                - saturation_vapor_pressure_kpa(stats.dew_mean_c[day]))
                * KPA_TO_PA;
            ramp_down(vpd_pa, GSI_VPD_MIN_PA, GSI_VPD_MAX_PA)
        };
        let i_photo = ramp_up(
            day_length_hours(latitude_deg, (day + 1) as f64),
            GSI_PHOTOPERIOD_MIN_H,
            GSI_PHOTOPERIOD_MAX_H,
        );
        *value = i_tmin * i_vpd * i_photo;
    }

    let half = i64::from((GSI_WINDOW_DAYS - 1) / 2);
    (0..DAYS as i64)
        .map(|day| {
            let mut sum = 0.0;
            for offset in -half..=half {
                sum += daily[(day + offset).rem_euclid(DAYS as i64) as usize];
            }
            sum / f64::from(GSI_WINDOW_DAYS)
        })
        .collect()
}

/// Which calendar months, January first, a drawn deciduous tree is in leaf: the smoothed index on
/// each month's 15th day above 0.5, read for a watered garden tree (Decision Record 26). The bake
/// reads one figure per month, so the 15th stands for the whole month
pub fn leaf_on_months_for(site: &Site, series: &HourlySeries) -> [bool; 12] {
    let smoothed = growing_season_index(series, site.location.latitude_deg, true);
    std::array::from_fn(|month| at(&smoothed, MONTH_START_DAY[month] as usize + 14) > GSI_LEAF_ON)
}
