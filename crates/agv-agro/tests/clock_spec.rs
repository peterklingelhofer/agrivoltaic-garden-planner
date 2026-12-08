//! The clock held to the published figures it can be checked against and to the cases the
//! TypeScript's own tests pin (`src/sim/phenology.test.ts`, `src/data/growing-window.test.ts`,
//! `src/recommend/calendar.test.ts` and `src/recommend/frost.test.ts`).
//!
//! Spencer 1971 ("Fourier series representation of the position of the sun", Search 2(5): 172)
//! is quoted from the paper as reposted to the Sundial mailing list on 7 February 1998, at
//! https://www.mail-archive.com/sundial@uni-koeln.de/msg01050.html. FAO-56 is Allen et al. 1998,
//! Irrigation and Drainage Paper 56, Annex 2 at https://www.fao.org/4/x0490e/x0490e0j.htm, whose
//! Table 2.7 is the image https://www.fao.org/4/x0490e/x0490e0v.jpg. A table row is quoted with
//! its cells joined by ` | `.
//!
//! Every other expected figure is worked by hand from the rule under test, or is the TypeScript's
//! own output where the comment says so. Whether the Rust and the TypeScript agree to the last
//! digit is the parity test's claim

use std::f64::consts::PI;

use agv_agro::clock::{
    day_label, day_length_hours, day_runs, first_day_at_or_above, first_day_of_month, forward_days,
    frost_reading, growing_season_index, growing_window_for, leaf_on_months_for,
    maturity_days_from, month_of_day, monthly_value_on_day, months_in_window, season_anchors,
    season_origin, shelter_of, signed_days, spencer_declination, wrap_day_of_year, DayRun,
    FrostReading, FrostShelter, SeasonAnchors, MONTH_MID_DAY, MONTH_START_DAY, OPEN_SKY_ABOVE,
    SHELTERED_BELOW,
};
use agv_agro::types::{
    BedLight, ByPercentile, DtmReference, ExceedancePercentile, GrowingWindow, Site,
    ThermalRequirement,
};
use agv_agro::water::HourlySeries;
use agv_agro::Cited;
use agv_sim::{spa_position, Observer};
use serde_json::Value;

const SITE: &str = include_str!("fixtures/site.json");
const BED_LIGHT: &str = include_str!("fixtures/bed-light.json");
const HOURS: usize = 8760;

// the monthly means `src/data/growing-window.test.ts` and `src/recommend/calendar.test.ts` use
const NORTH_MEANS: [f64; 12] = [
    -2.0, 0.0, 5.0, 11.0, 17.0, 22.0, 24.0, 23.0, 19.0, 12.0, 6.0, 0.0,
];
const SOUTH_MEANS: [f64; 12] = [
    24.0, 23.0, 19.0, 12.0, 6.0, 0.0, -2.0, 0.0, 5.0, 11.0, 17.0, 22.0,
];
const TROPICAL_MEANS: [f64; 12] = [
    21.0, 23.0, 27.0, 30.0, 30.0, 27.0, 25.0, 24.0, 25.0, 25.0, 22.0, 20.0,
];
const MELBOURNE_MEANS: [f64; 12] = [
    20.0, 20.0, 18.0, 15.0, 12.0, 9.0, 8.0, 9.0, 12.0, 14.0, 17.0, 19.0,
];
const PHOENIX_MEAN_TEMP_C: [f64; 12] = [
    11.7, 13.7, 17.7, 22.3, 27.6, 33.0, 35.0, 34.2, 30.9, 24.2, 16.9, 11.3,
];

/// `siteFixture()` from `src/recommend/testkit.ts`, a test site at 42.37 N with its last spring
/// freeze on day 125 and first fall freeze on day 280 at the 20th percentile, and `NORTH_MEANS`
/// as its normals
fn fixture_site() -> Site {
    serde_json::from_str(SITE).expect("the fixture site reads")
}

fn every<T: Copy>(value: T) -> ByPercentile<T> {
    ByPercentile {
        p10: value,
        p20: value,
        p30: value,
        p40: value,
        p50: value,
    }
}

/// The fixture site under other monthly means, with a frost curve whose last spring and first
/// fall freeze are the two days given at every percentile, or a record with no frost at any
/// percentile where `freezes` is `None`
fn site_with(means: [f64; 12], freezes: Option<(f64, f64)>) -> Site {
    let mut site = fixture_site();
    site.normals.monthly_mean_temp_c = means.to_vec();
    let curve = &mut site.frost[0];
    match freezes {
        Some((last_spring, first_fall)) => {
            curve.last_spring_freeze = every(last_spring);
            curve.first_fall_freeze = every(first_fall);
            curve.frost_free = every(false);
        }
        None => {
            curve.frost_free = every(true);
            curve.frost_years = 0;
        }
    }
    site
}

fn at_latitude(latitude_deg: f64) -> Site {
    let mut site = fixture_site();
    site.location.latitude_deg = latitude_deg;
    site
}

/// An hourly year on one clock offset, with every column the index doesn't read left at zero
fn hourly_year(dry_bulb_c: Vec<f32>, dew_point_c: Vec<f32>, offset_minutes: i32) -> HourlySeries {
    HourlySeries {
        utc_millis: (0..HOURS).map(|hour| hour as f64 * 3_600_000.0).collect(),
        ghi_w_m2: vec![0.0; HOURS],
        dry_bulb_c,
        dew_point_c,
        wind_speed_m_s: vec![0.0; HOURS],
        pressure_mb: vec![0.0; HOURS],
        source: "open-meteo".to_owned(),
        offset_minutes: vec![offset_minutes; HOURS],
    }
}

/// Every hour of the year at one air temperature and one dew point, on UTC
fn steady_year(air_c: f32, dew_c: f32) -> HourlySeries {
    hourly_year(vec![air_c; HOURS], vec![dew_c; HOURS], 0)
}

/// `syntheticYear` from `src/sim/phenology.test.ts`, in its arithmetic: an annual cosine warmest
/// on day index 202 plus `phase_shift_days`, a diurnal sine, and the dew point the day's
/// depression below the air, each hour stored as a `Float32Array` stores it
fn synthetic_year(
    mean_c: f64,
    amplitude_c: f64,
    diurnal_c: f64,
    dew_depression_c: impl Fn(usize) -> f64,
    phase_shift_days: f64,
) -> HourlySeries {
    let mut dry_bulb_c = Vec::with_capacity(HOURS);
    let mut dew_point_c = Vec::with_capacity(HOURS);
    for hour in 0..HOURS {
        let day_of_year = hour / 24;
        let hour_of_day = hour % 24;
        let annual = mean_c
            + amplitude_c
                * ((2.0 * PI * (day_of_year as f64 - 202.0 - phase_shift_days)) / 365.0).cos();
        let diurnal = (diurnal_c / 2.0) * ((2.0 * PI * (hour_of_day as f64 - 6.0)) / 24.0).sin();
        let temperature = annual + diurnal;
        dry_bulb_c.push(temperature as f32);
        dew_point_c.push((temperature - dew_depression_c(day_of_year)) as f32);
    }
    hourly_year(dry_bulb_c, dew_point_c, 0)
}

/// The dry-season dew depression of `src/sim/phenology.test.ts`: 30 C from day index 151 (June
/// 1) up to 304 (November 1), 2 C otherwise
fn dry_season(day_of_year: usize) -> f64 {
    if (151..304).contains(&day_of_year) {
        30.0
    } else {
        2.0
    }
}

/// True where the twelve months hold one contiguous run, wrapping past December allowed
fn is_contiguous_cycle(months: &[bool; 12]) -> bool {
    (0..12)
        .filter(|&month| months[month] && !months[(month + 11) % 12])
        .count()
        <= 1
}

fn thermal(
    gdd_base_c: f64,
    gdd_upper_cutoff_c: Option<f64>,
    gdd_to_maturity: f64,
    days_to_maturity: f64,
) -> ThermalRequirement {
    ThermalRequirement {
        gdd_base_c,
        gdd_upper_cutoff_c,
        gdd_to_maturity,
        days_to_maturity,
        dtm_reference: DtmReference::Sow,
    }
}

fn bed_seeing(sky_view_factor: f64) -> BedLight {
    let mut light: BedLight = serde_json::from_str(BED_LIGHT).expect("the fixture bed light reads");
    light.sky_view_factor = sky_view_factor;
    light
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

// Day length and the declination

/// The sun's center crosses the horizon six hours either side of noon at the equator whatever
/// its declination. FAO-56 Table 2.7's row for latitude 0 prints "12.0" in all twelve months
#[test]
fn day_length_is_twelve_hours_at_the_equator_on_every_day() {
    for day in 1..=365 {
        let hours = day_length_hours(0.0, f64::from(day));
        assert!((hours - 12.0).abs() < 0.1, "day {day}: {hours} h");
    }
}

/// `src/sim/phenology.test.ts`: "is 24 h at latitude 80 on the June solstice and 0 h on the
/// December one"
#[test]
fn day_length_is_a_whole_day_at_80_n_on_day_172_and_none_on_day_355() {
    assert_eq!(day_length_hours(80.0, 172.0), 24.0);
    assert_eq!(day_length_hours(80.0, 355.0), 0.0);
}

/// `dayLengthHours(42.37, 172)` in `src/sim/phenology.ts` returns 15.108064207074888 under Bun
/// 1.4.2, run on 2026-10-30, and no TypeScript test pins this day. An almanac's sunrise to sunset
/// counts from the sun's upper edge with refraction, a horizon 0.833 degrees down, which the same
/// formula puts at 15.29 h here, so no almanac figure for the date meets 0.1 h of this
/// geometric day. FAO-56's table on the same definition is the next test
#[test]
fn day_length_at_42_37_n_on_day_172_is_the_typescripts() {
    let hours = day_length_hours(42.37, 172.0);
    assert!((hours - 15.108064207074888).abs() < 0.1, "{hours} h");
}

/// FAO-56 Annex 2, Table 2.7, "Mean daylight hours (N) for different latitudes for the 15th of
/// the month", from its equation 34, the same geometric day. Its row for 42 N reads "9.3 | 10.4 |
/// 11.7 | 13.2 | 14.4 | 15.0 | 14.8 | 13.7 | 12.3 | 10.8 | 9.6 | 9.0". The table's declination is
/// FAO's equation 24, one sine wave, which measured against `agv_sim::spa_position` on
/// 2026-10-30 sits up to 1.26 degrees off in October 2024. That puts its October figure at 42 N
/// 0.2 h under this one. Near the solstices the two declinations meet, so June and December are
/// the months the table checks
#[test]
fn day_length_meets_fao_56_table_2_7_at_42_n_around_the_solstices() {
    // the 15th of June and of December are days 166 and 349
    let june = day_length_hours(42.0, 166.0);
    assert!((june - 15.0).abs() < 0.1, "June: {june} h");
    let december = day_length_hours(42.0, 349.0);
    assert!((december - 9.0).abs() < 0.1, "December: {december} h");
    // `src/sim/phenology.test.ts`: "is between 8 and 9 h at latitude 42 in late December"
    let late_december = day_length_hours(42.0, 355.0);
    assert!(
        late_december > 8.0 && late_december < 9.0,
        "{late_december} h"
    );
}

/// Spencer: "This series estimates D with a maximum error of 0.0006 radians (<3')". The SPA is
/// `agv_sim::spa_position` at noon UTC on each day of 2024, for an observer at 0 N 0 E at sea
/// level. Moving the observer to Amherst shifts its topocentric declination by 0.0023 degrees at
/// most on these days.
///
/// Spencer fitted the series to the 1950 almanac and wrote that the leap-year cycle "causes
/// changes in the declination varying from the order of + or - 10' at the equinoxes, where the
/// effect is greatest, to less than 1' at the solstices", and that "the minimum change in 24
/// hours, which occurs at the solstices is less than 1'". 2024 is a leap year, and the series
/// fits the SPA best at 0h UTC, half a day from noon. So the days here sit a week either side of
/// each solstice, where both effects are least. Over every day of 2024 at noon UTC the two part
/// by 0.237 degrees at most, on 23 September, and by 0.043 degrees at most at 0h UTC (measured on
/// 2026-10-30)
#[test]
fn spencer_declination_is_within_its_stated_error_of_the_spa_around_the_solstices() {
    // 00:00 UTC on 1 January 2024
    const START_OF_2024_MS: f64 = 1_704_067_200_000.0;
    const MS_PER_DAY: f64 = 86_400_000.0;
    let observer = Observer {
        latitude_deg: 0.0,
        longitude_deg: 0.0,
        elevation_m: 0.0,
        pressure_mb: 1013.25,
        temperature_c: 12.0,
    };
    let stated_error_deg = 0.0006_f64.to_degrees();
    for day in [166_u32, 172, 356, 362] {
        let noon_utc = START_OF_2024_MS + f64::from(day - 1) * MS_PER_DAY + MS_PER_DAY / 2.0;
        let spa_deg = spa_position(noon_utc, &observer).declination_deg;
        // NOAA's year angle at noon UTC: the day of the 2024 calendar less one, over 365
        let year_angle = (2.0 * PI * f64::from(day - 1)) / 365.0;
        let spencer_deg = spencer_declination(year_angle).to_degrees();
        assert!(
            (spencer_deg - spa_deg).abs() <= stated_error_deg,
            "day {day}: Spencer {spencer_deg}, SPA {spa_deg}"
        );
    }
}

// The Growing Season Index

/// Moist air holds the deficit indicator at 1, a minimum of 25 C holds the temperature one at 1,
/// and the equator's 12 h day clears the photoperiod ceiling of 11 h. So every day's product is 1
/// and so is every 21-day mean
#[test]
fn the_index_is_one_all_year_where_it_is_warm_moist_and_long_day() {
    let series = steady_year(25.0, 25.0);
    for watered in [false, true] {
        let index = growing_season_index(&series, 0.0, watered);
        assert_eq!(index.len(), 365);
        assert!(index.iter().all(|&value| value == 1.0), "{index:?}");
    }
    assert_eq!(leaf_on_months_for(&at_latitude(0.0), &series), [true; 12]);
}

/// The temperature indicator is 0 at a minimum of -2 C and below, and it multiplies the other two
#[test]
fn the_index_is_zero_all_year_where_the_minimum_never_rises_above_minus_2_c() {
    let at_the_floor = steady_year(-2.0, -2.0);
    let index = growing_season_index(&at_the_floor, 0.0, false);
    assert!(index.iter().all(|&value| value == 0.0), "{index:?}");
    // `src/sim/phenology.test.ts`: "never puts a site in leaf whose minimum never rises above -2 C"
    let cold = synthetic_year(-10.0, 0.0, 0.0, |_| 0.0, 0.0);
    assert_eq!(leaf_on_months_for(&at_latitude(60.0), &cold), [false; 12]);
}

/// Air at 35 C over a dew point of -5 C is a deficit of about 5200 Pa, past the indicator's 4100
/// Pa ceiling, so the paper's own reading is 0 every day. A watered tree holds the term at 1
#[test]
fn watered_holds_the_deficit_term_at_one() {
    let dry = steady_year(35.0, -5.0);
    let landscape = growing_season_index(&dry, 0.0, false);
    assert!(landscape.iter().all(|&value| value == 0.0), "{landscape:?}");
    let garden = growing_season_index(&dry, 0.0, true);
    assert!(garden.iter().all(|&value| value == 1.0), "{garden:?}");
}

/// Only the last day of the year is warm, so only its product is 1. The mean is centered on each
/// day and wraps, so the last day lifts the first ten days of January, and the window that ends
/// the day before it doesn't see it
#[test]
fn the_smoothing_wraps_a_spike_on_the_last_day_into_january() {
    let air: Vec<f32> = (0..HOURS)
        .map(|hour| if hour / 24 == 364 { 20.0 } else { -10.0 })
        .collect();
    let index = growing_season_index(&hourly_year(air.clone(), air, 0), 0.0, true);
    let one_day = 1.0 / 21.0;
    assert_eq!(index[0], one_day);
    assert_eq!(index[9], one_day);
    assert_eq!(index[10], 0.0);
    assert_eq!(index[353], 0.0);
    assert_eq!(index[354], one_day);
    assert_eq!(index[364], one_day);
}

/// A month reads the index on its 15th day, which stands for the whole month (Decision Record
/// 26). This year is warm from 16 April (day index 105) to 24 August and again from 15 September
/// (index 257). The mean on 15 April holds ten warm days of 21, under 0.5, and the mean on 15
/// September holds eleven, over it. A reading a day late would put April in leaf, and one a day
/// early would leave September bare
#[test]
fn a_month_reads_the_index_on_its_15th() {
    let warm = |day: usize| (105..236).contains(&day) || day >= 257;
    let air: Vec<f32> = (0..HOURS)
        .map(|hour| if warm(hour / 24) { 20.0 } else { -10.0 })
        .collect();
    let series = hourly_year(air.clone(), air, 0);
    let index = growing_season_index(&series, 0.0, true);
    assert_eq!(index[104], 10.0 / 21.0);
    assert_eq!(index[257], 11.0 / 21.0);
    let mut may_on = [true; 12];
    may_on[..4].fill(false);
    assert_eq!(leaf_on_months_for(&at_latitude(0.0), &series), may_on);
}

/// An hour belongs to the day on the site's clock. Five hours west of UTC, the cold local 1
/// January is UTC hours 5 to 28, so it's one cold day. Read on UTC, those hours fall across two
#[test]
fn an_hour_lands_on_its_local_day() {
    let air: Vec<f32> = (0..HOURS)
        .map(|hour| {
            if (5..=28).contains(&hour) {
                -10.0
            } else {
                20.0
            }
        })
        .collect();
    let local = hourly_year(air.clone(), air.clone(), -300);
    assert_eq!(growing_season_index(&local, 0.0, true)[0], 20.0 / 21.0);
    let utc = hourly_year(air.clone(), air, 0);
    assert_eq!(growing_season_index(&utc, 0.0, true)[0], 19.0 / 21.0);
}

/// `src/sim/phenology.test.ts`: "gives a temperate northern site a contiguous season holding July
/// and excluding January", and "mirrors that season across the equator, holding January and
/// excluding July"
#[test]
fn a_temperate_season_is_in_leaf_through_summer_on_either_side_of_the_equator() {
    let north = synthetic_year(8.5, 13.5, 5.0, |_| 3.0, 0.0);
    let months = leaf_on_months_for(&at_latitude(42.0), &north);
    assert!(months[6] && !months[0], "{months:?}");
    assert!(is_contiguous_cycle(&months), "{months:?}");

    let south = synthetic_year(8.5, 13.5, 5.0, |_| 3.0, 182.5);
    let months = leaf_on_months_for(&at_latitude(-42.0), &south);
    assert!(months[0] && !months[6], "{months:?}");
    assert!(is_contiguous_cycle(&months), "{months:?}");
}

/// `src/sim/phenology.test.ts`: "bares a tropical dry season where the dew point sits 30 C below
/// the temperature", and "keeps a drawn tree at that same site in leaf through the dry season,
/// being watered"
#[test]
fn a_dry_season_bares_the_landscape_and_leaves_a_watered_tree_in_leaf() {
    let series = synthetic_year(33.0, 0.0, 6.0, dry_season, 0.0);
    let index = growing_season_index(&series, 10.0, false);
    let mid_month = [14, 45, 73, 104, 134, 165, 195, 226, 257, 287, 318, 348];
    let bare: Vec<bool> = mid_month.iter().map(|&day| index[day] < 0.5).collect();
    assert_eq!(bare[5..10], [true; 5]);
    assert!(!bare[0] && !bare[11], "{bare:?}");
    assert_eq!(leaf_on_months_for(&at_latitude(10.0), &series), [true; 12]);
}

// The growing window

/// `src/data/growing-window.test.ts`: "is the whole year where the record holds no frost and
/// every month reaches 10 C"
#[test]
fn a_frost_free_tropical_site_grows_all_year() {
    let site = site_with(TROPICAL_MEANS, None);
    assert_eq!(
        growing_window_for(&site, ExceedancePercentile::P20),
        GrowingWindow {
            start_month: 1,
            end_month: 12
        }
    );
}

/// `src/data/growing-window.test.ts`: "the fixture's curve: day 125 (May 5) to day 280 (October
/// 7) at the usual 20% risk", and "playing it safe waits for day 130 and stops at day 275, which
/// is still May to October". At the 50th percentile the curve reads day 110, April 20. A freeze
/// on a month's last day stays in that month: day 120 is April 30 and day 304 is October 31
#[test]
fn a_frosted_site_grows_from_the_spring_frost_month_to_the_autumn_one() {
    let site = fixture_site();
    let may_to_october = GrowingWindow {
        start_month: 5,
        end_month: 10,
    };
    assert_eq!(
        growing_window_for(&site, ExceedancePercentile::P20),
        may_to_october
    );
    assert_eq!(
        growing_window_for(&site, ExceedancePercentile::P10),
        may_to_october
    );
    assert_eq!(
        growing_window_for(&site, ExceedancePercentile::P50).start_month,
        4
    );
    let month_ends = site_with(NORTH_MEANS, Some((120.0, 304.0)));
    assert_eq!(
        growing_window_for(&month_ends, ExceedancePercentile::P20),
        GrowingWindow {
            start_month: 4,
            end_month: 10
        }
    );
}

/// Frost-free from day 180 (June 29) to day 200 (July 19) is two months, June and July, so the
/// window is the warmest quarter, June to August by `NORTH_MEANS`.
/// `src/data/growing-window.test.ts` gives the same three months for its polar site. A frost-free
/// record whose means reach 10 C in two months alone falls back the same way
#[test]
fn fewer_than_three_frost_free_months_fall_back_to_the_warmest_quarter() {
    let june_to_august = GrowingWindow {
        start_month: 6,
        end_month: 8,
    };
    let short = site_with(NORTH_MEANS, Some((180.0, 200.0)));
    assert_eq!(
        growing_window_for(&short, ExceedancePercentile::P20),
        june_to_august
    );
    let two_warm_months = [
        1.0, 2.0, 3.0, 4.0, 5.0, 11.0, 12.0, 6.0, 2.0, 1.0, 0.0, -1.0,
    ];
    let cool = site_with(two_warm_months, None);
    assert_eq!(
        growing_window_for(&cool, ExceedancePercentile::P20),
        june_to_august
    );
    // the southern polar case: December, January and February
    let south = site_with(SOUTH_MEANS, Some((180.0, 200.0)));
    assert_eq!(
        growing_window_for(&south, ExceedancePercentile::P20),
        GrowingWindow {
            start_month: 12,
            end_month: 2
        }
    );
}

/// `src/data/growing-window.test.ts`: "this synthetic year frosts from early June to early
/// September, so September to June", and Melbourne's frost-free months whose mean reaches 10 C
/// run September to May
#[test]
fn a_southern_window_wraps_past_december() {
    let frosted = site_with(SOUTH_MEANS, Some((250.0, 155.0)));
    let window = growing_window_for(&frosted, ExceedancePercentile::P20);
    assert_eq!(
        window,
        GrowingWindow {
            start_month: 9,
            end_month: 6
        }
    );
    assert_eq!(months_in_window(window), [8, 9, 10, 11, 0, 1, 2, 3, 4, 5]);

    let melbourne = site_with(MELBOURNE_MEANS, None);
    assert_eq!(
        growing_window_for(&melbourne, ExceedancePercentile::P20),
        GrowingWindow {
            start_month: 9,
            end_month: 5
        }
    );
}

// The season's anchors and the monthly-normal curve

/// `src/recommend/calendar.test.ts`: "December is Phoenix's coldest month, and its midpoint is day
/// 350", a flat tropical year turns over at the middle of January, day 16, and "southern
/// hemisphere: the year turns over in July", day 197
#[test]
fn the_season_origin_is_the_middle_of_the_coldest_month() {
    assert_eq!(season_origin(&PHOENIX_MEAN_TEMP_C), 350.0);
    assert_eq!(season_origin(&[26.0; 12]), 16.0);
    assert_eq!(season_origin(&SOUTH_MEANS), 197.0);
}

/// `src/recommend/calendar.test.ts`: "anchors the season on the coldest point of the year and spans
/// the whole of it". The tropical record's coldest month is December, so the origin is day 350
#[test]
fn with_no_frost_both_anchors_sit_on_the_origin() {
    let anchors = season_anchors(&site_with(TROPICAL_MEANS, None), ExceedancePercentile::P20);
    assert_eq!(
        anchors,
        SeasonAnchors {
            last_spring_freeze: 350.0,
            first_fall_freeze: 350.0,
            frost_free_days: 365.0,
            frost_free: true,
            frost_years: 0,
            threshold_c: 0.0,
            origin: 350.0,
        }
    );
}

/// The fixture's 20th percentile pair is day 125 to day 280, 155 days, the curve's own
/// `frostFreeDays` there. `src/recommend/calendar.test.ts` measures its southern pair, day 283 to
/// day 105, as 187 days forward across new year
#[test]
fn with_frost_the_frost_free_days_are_the_forward_distance() {
    let anchors = season_anchors(&fixture_site(), ExceedancePercentile::P20);
    assert_eq!(
        (
            anchors.last_spring_freeze,
            anchors.first_fall_freeze,
            anchors.frost_free_days,
            anchors.origin
        ),
        (125.0, 280.0, 155.0, 16.0)
    );
    assert!(!anchors.frost_free);
    assert_eq!(anchors.frost_years, 30);

    let southern = season_anchors(
        &site_with(SOUTH_MEANS, Some((283.0, 105.0))),
        ExceedancePercentile::P20,
    );
    assert_eq!(southern.frost_free_days, 187.0);
    assert_eq!(
        southern.frost_free_days,
        forward_days(southern.last_spring_freeze, southern.first_fall_freeze)
    );
}

/// January's midpoint is day 15.5 and February's day 45, so day 30.25 is halfway and reads the
/// mean of their -2 and 0. December's midpoint is day 349.5, so day 365 is halfway to January's
/// and reads the mean of 0 and -2
#[test]
fn the_monthly_curve_reads_each_midpoint_and_the_line_between() {
    for (month, &middle) in MONTH_MID_DAY.iter().enumerate() {
        assert_eq!(
            monthly_value_on_day(&NORTH_MEANS, middle),
            NORTH_MEANS[month]
        );
    }
    assert_eq!(monthly_value_on_day(&NORTH_MEANS, 30.25), -1.0);
    assert_eq!(monthly_value_on_day(&NORTH_MEANS, 365.0), -1.0);
}

/// The curve climbs from 5 C at March's midpoint, day 74.5, to 11 C at April's, day 105: 9.82 C on
/// day 99 and 10.02 C on day 100. From day 300 the search runs through the winter and wraps to the
/// same spring day. No day of these normals reaches 25 C
#[test]
fn the_first_day_at_or_above_a_threshold() {
    assert_eq!(first_day_at_or_above(&NORTH_MEANS, 10.0, 16.0), Some(100.0));
    assert_eq!(
        first_day_at_or_above(&NORTH_MEANS, 10.0, 300.0),
        Some(100.0)
    );
    assert_eq!(first_day_at_or_above(&NORTH_MEANS, 25.0, 16.0), None);
}

// Day runs and degree-days to maturity

/// The coldest month of `SOUTH_MEANS` is July, which starts on day 182, so the whole-year run
/// starts there and ends the day before
#[test]
fn a_year_that_always_fits_is_one_run_from_the_coldest_months_first_day() {
    assert_eq!(
        day_runs(|_| true, &SOUTH_MEANS),
        [DayRun {
            start: 182,
            end: 181,
            days: 365
        }]
    );
    assert_eq!(
        day_runs(|_| true, &NORTH_MEANS),
        [DayRun {
            start: 1,
            end: 365,
            days: 365
        }]
    );
    assert!(day_runs(|_| false, &NORTH_MEANS).is_empty());
}

#[test]
fn a_run_across_new_year_is_read_whole() {
    assert_eq!(
        day_runs(|day| day >= 350 || day <= 20, &NORTH_MEANS),
        [DayRun {
            start: 350,
            end: 20,
            days: 36
        }]
    );
}

/// The two 11-day runs tie, so they keep the order the walk met them in, as JavaScript's stable
/// sort keeps them
#[test]
fn runs_come_longest_first() {
    let fits = |day: u32| {
        (10..=20).contains(&day) || (100..=150).contains(&day) || (200..=210).contains(&day)
    };
    assert_eq!(
        day_runs(fits, &NORTH_MEANS),
        [
            DayRun {
                start: 100,
                end: 150,
                days: 51
            },
            DayRun {
                start: 10,
                end: 20,
                days: 11
            },
            DayRun {
                start: 200,
                end: 210,
                days: 11
            },
        ]
    );
}

/// A flat 30 C year over a base of 10 C supplies 20 degree-days a day, so 1000 take 50 days. A
/// catalog figure of 70 days is the floor, and one of 30 days gives way to the 50
#[test]
fn maturity_days_floor_at_the_catalog_figure() {
    let warm = [30.0; 12];
    assert_eq!(
        maturity_days_from(&thermal(10.0, None, 1000.0, 70.0), &warm, 120.0),
        Some(70.0)
    );
    assert_eq!(
        maturity_days_from(&thermal(10.0, None, 1000.0, 30.0), &warm, 120.0),
        Some(50.0)
    );
}

#[test]
fn maturity_days_are_none_in_a_year_too_cold() {
    assert_eq!(
        maturity_days_from(&thermal(10.0, None, 1000.0, 70.0), &[5.0; 12], 120.0),
        None
    );
}

/// A cutoff of 25 C caps each day at 15 degree-days over the 10 C base, so 1000 take 67 days
#[test]
fn the_upper_cutoff_caps_the_daily_increment() {
    assert_eq!(
        maturity_days_from(&thermal(10.0, Some(25.0), 1000.0, 30.0), &[30.0; 12], 120.0),
        Some(67.0)
    );
}

// The day-of-year circle

/// `Math.round` takes a half toward positive infinity, so -0.5 rounds to 0, which is day 365, and
/// 0.5 rounds to day 1
#[test]
fn the_day_of_year_circle() {
    assert_eq!(wrap_day_of_year(0.0), 365.0);
    assert_eq!(wrap_day_of_year(366.0), 1.0);
    assert_eq!(wrap_day_of_year(-0.5), 365.0);
    assert_eq!(wrap_day_of_year(0.5), 1.0);
    assert!(wrap_day_of_year(f64::NAN).is_nan());
    assert_eq!(forward_days(360.0, 10.0), 15.0);
    assert_eq!(signed_days(360.0, 10.0), 15.0);
    assert_eq!(signed_days(10.0, 360.0), -15.0);
    assert_eq!(first_day_of_month(1), 1);
    assert_eq!(first_day_of_month(3), 60);
    assert_eq!(first_day_of_month(12), 335);
    assert_eq!(first_day_of_month(13), 1);
}

/// `month_of_day` takes the zero-based day index both TypeScript copies take
#[test]
fn months_and_labels() {
    assert_eq!(month_of_day(0.0), 1);
    assert_eq!(month_of_day(58.0), 2);
    assert_eq!(month_of_day(59.0), 3);
    assert_eq!(month_of_day(364.0), 12);
    assert_eq!(month_of_day(-1.0), 1);
    assert_eq!(month_of_day(400.0), 12);
    assert_eq!(MONTH_START_DAY[11], 334);
    // `dayLabel`'s own example, "Dec 27", is day 361
    assert_eq!(day_label(361.0), "Dec 27");
    assert_eq!(day_label(60.0), "Mar 1");
    assert_eq!(day_label(0.0), "Jan 1");
    assert_eq!(day_label(400.0), "Dec 31");
    assert_eq!(day_label(f64::NAN), "Jan 1");
    assert_eq!(
        months_in_window(GrowingWindow {
            start_month: 12,
            end_month: 2
        }),
        [11, 0, 1]
    );
    assert_eq!(
        months_in_window(GrowingWindow {
            start_month: 0,
            end_month: 13
        }),
        (0..12).collect::<Vec<u32>>()
    );
}

// The frost reading

/// `src/recommend/frost.test.ts` holds the edges: open at 0.85 and above, sheltered below 0.6,
/// partial between. Each edge is checked against the double just below it
#[test]
fn the_three_shelter_bands_at_their_edges() {
    let just_below = |edge: f64| f64::from_bits(edge.to_bits() - 1);
    assert_eq!(shelter_of(1.0), FrostShelter::Open);
    assert_eq!(shelter_of(OPEN_SKY_ABOVE), FrostShelter::Open);
    assert_eq!(
        shelter_of(just_below(OPEN_SKY_ABOVE)),
        FrostShelter::Partial
    );
    assert_eq!(shelter_of(0.75), FrostShelter::Partial);
    assert_eq!(shelter_of(SHELTERED_BELOW), FrostShelter::Partial);
    assert_eq!(
        shelter_of(just_below(SHELTERED_BELOW)),
        FrostShelter::Sheltered
    );
    assert_eq!(shelter_of(SHELTERED_BELOW - 0.01), FrostShelter::Sheltered);
    assert_eq!(shelter_of(0.0), FrostShelter::Sheltered);
}

/// The three sentences `frostReading` in `src/recommend/frost.ts` writes for a bed seeing 100%,
/// 75% and 50% of the sky, from `JSON.stringify` of its output under Bun 1.4.2 on 2026-10-30.
/// A 12.5% view prints as 13%, since `Math.round` takes a half up
#[test]
fn each_bands_sentence_is_the_typescripts_byte_for_byte() {
    let sentence = |sky_view_factor: f64| {
        frost_reading(&bed_seeing(sky_view_factor))
            .claim
            .value()
            .clone()
    };
    assert_eq!(
        sentence(1.0),
        "This bed sees 100% of the sky, which is open ground as far as frost is concerned. Nothing overhead is holding its heat in on a clear night"
    );
    assert_eq!(
        sentence(0.75),
        "This bed sees 75% of the sky, so on a still clear night what is overhead holds in some of its heat and the rest radiates away. A frost cloth works the same way. That should make a late spring or early autumn radiative frost a little less likely here than out in the open. It's no help against a cold air mass moving through, which is a different kind of frost"
    );
    assert_eq!(
        sentence(0.5),
        "This bed sees 50% of the sky, so on a still clear night what is overhead holds in much of its heat and the rest radiates away. A frost cloth works the same way. That should make a late spring or early autumn radiative frost a little less likely here than out in the open. It's no help against a cold air mass moving through, which is a different kind of frost"
    );
    assert!(sentence(0.125).starts_with("This bed sees 13% of the sky, so"));
}

// Serialization

/// The keys the TypeScript's `SeasonAnchors`, `DayRun` and `FrostReading` interfaces name, and
/// the claim `citedInferred` writes
#[test]
fn anchors_runs_and_readings_serialize_as_the_typescript_reads_them() {
    let anchors = season_anchors(&fixture_site(), ExceedancePercentile::P20);
    let written = serde_json::to_value(anchors).expect("serializes");
    assert_eq!(
        keys(&written),
        [
            "firstFallFreeze",
            "frostFree",
            "frostFreeDays",
            "frostYears",
            "lastSpringFreeze",
            "origin",
            "thresholdC"
        ]
    );
    assert_eq!(
        serde_json::from_value::<SeasonAnchors>(written).expect("reads back"),
        anchors
    );

    let run = DayRun {
        start: 350,
        end: 20,
        days: 36,
    };
    let written = serde_json::to_value(run).expect("serializes");
    assert_eq!(keys(&written), ["days", "end", "start"]);
    assert_eq!(
        serde_json::from_value::<DayRun>(written).expect("reads back"),
        run
    );

    let reading = frost_reading(&bed_seeing(0.5));
    let written = serde_json::to_value(&reading).expect("serializes");
    assert_eq!(keys(&written), ["claim", "shelter", "skyViewFactor"]);
    assert_eq!(written["shelter"], "sheltered");
    let claim = &written["claim"];
    assert_eq!(claim["provenance"], "inferred");
    assert_eq!(claim["tier"], "C");
    assert_eq!(
        claim["citations"],
        serde_json::json!(["oke1981-canyon-svf", "snyder2005-fao-frost-protection"])
    );
    let basis = claim["basis"].as_str().expect("a basis");
    assert!(basis.starts_with("Oke 1981 establishes the sky view factor"));
    let caveat = claim["caveat"].as_str().expect("a caveat");
    assert!(caveat.starts_with("No temperature and no shifted frost date is derived from this"));
    assert!(caveat.contains("reduce chill accumulation"));
    assert!(matches!(reading.claim, Cited::Inferred { .. }));
    assert_eq!(
        serde_json::from_value::<FrostReading>(written).expect("reads back"),
        reading
    );
}
