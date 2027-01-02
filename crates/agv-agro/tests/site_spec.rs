//! The site computed from weather, held to `src/data/agronomy.test.ts` and the `siteForYear`
//! cases of `src/data/site.test.ts`, ported one to one, and to figures worked by hand from the
//! models.
//!
//! The site is `tests/fixtures/site.json`, which is `siteFixture()` of `src/recommend/testkit.ts`,
//! and the measured year is `syntheticYear` of `src/data/testkit.ts`, each hour stored in `f32` as
//! its `Float32Array` stores it. The Utah bands are those of Richardson, Seeley and Walker 1974
//! (HortScience 9:331-332), and the Dynamic model's constants those of Fishman, Erez and
//! Couvillon 1987 and Erez, Fishman, Linsley-Noakes and Allan 1990. Each hand-worked figure shows
//! its working in the comment above its test. Whether the Rust and the TypeScript agree to the
//! last digit is the parity test's claim

use std::f64::consts::PI;

use agv_agro::site::{
    accumulated_gdd_curve, chill_accumulation, chilling_hours, daily_temperature,
    dynamic_chill_portions, frost_exceedance_curve, gdd_day, heat_days_above,
    is_northern_hemisphere, normals_of_year, season_gdd, site_for_year, site_water_limitation,
    utah_chill_units, CHILL_CEILING_C, CHILL_SEASON_NORTH, CHILL_SEASON_SOUTH,
    DEFAULT_FROST_PERCENTILE, EXCEEDANCE_PERCENTILES, FROST_THRESHOLDS_C,
};
use agv_agro::types::{
    ByPercentile, ExceedancePercentile, FrostExceedanceCurve, SeasonGdd, Site, WeatherSourceId,
    WeatherYear,
};
use agv_agro::water::{
    daily_weather_from_tmy, reference_et, water_limitation_of, Et0Method, HourlySeries,
    WaterLimitationInput,
};
use agv_sim::units::{mol_per_m2_from_wh_per_m2, PAR_FRACTION_DEFAULT};
use serde_json::Value;

const SITE: &str = include_str!("fixtures/site.json");
const HOURS: usize = 8760;
const DAYS: usize = 365;
const MONTH_LENGTH_DAYS: [usize; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

fn fixture_site() -> Site {
    serde_json::from_str(SITE).expect("the fixture site reads")
}

fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() < tolerance,
        "{actual} isn't within {tolerance} of {expected}"
    );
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

/// A record's five values, from the 10th percentile to the 50th
fn values<T: Copy>(record: &ByPercentile<T>) -> [T; 5] {
    [record.p10, record.p20, record.p30, record.p40, record.p50]
}

/// The fixture site's curve with one last spring and one first fall freeze at every percentile
fn frost_between(last_spring_freeze: f64, first_fall_freeze: f64) -> FrostExceedanceCurve {
    let mut curve = fixture_site().frost[0];
    curve.last_spring_freeze = every(last_spring_freeze);
    curve.first_fall_freeze = every(first_fall_freeze);
    curve
}

/// The season at the default percentile, for a curve whose five percentiles are one
fn season_at_default(weather: &WeatherYear, frost: &FrostExceedanceCurve) -> SeasonGdd {
    *season_gdd(weather, frost).at(DEFAULT_FROST_PERCENTILE)
}

/// The options of `syntheticYear`, with its defaults
#[derive(Debug, Clone, Copy)]
struct Synthetic {
    year: u32,
    mean_c: f64,
    seasonal_c: f64,
    diurnal_c: f64,
    rain_mm_per_hour: Option<f32>,
    humid: bool,
    latitude_deg: f64,
}

impl Default for Synthetic {
    fn default() -> Self {
        Self {
            year: 2021,
            mean_c: 9.0,
            seasonal_c: 13.0,
            diurnal_c: 6.0,
            rain_mm_per_hour: None,
            humid: true,
            latitude_deg: 42.37,
        }
    }
}

/// `Date.UTC(year, 0, 1)`
fn new_year_utc_millis(year: u32) -> f64 {
    let leap = |year: u32| {
        (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
    };
    let days: u32 = (1970..year)
        .map(|year| if leap(year) { 366 } else { 365 })
        .sum();
    f64::from(days) * 86_400_000.0
}

/// `syntheticYear` from `src/data/testkit.ts`, in its arithmetic: a year with a real diurnal
/// swing, a real seasonal swing, a dew point and wind, coldest in late January and warmest in late
/// July, its minimum before dawn and its maximum mid-afternoon. The series names no zone, so every
/// hour sits on its fixed UTC-5
fn synthetic_year(options: Synthetic) -> WeatherYear {
    let start = new_year_utc_millis(options.year);
    let latitude = (options.latitude_deg * PI) / 180.0;
    let mut weather = year_of(Vec::with_capacity(HOURS));
    weather.utc_offset_hours = -5.0;
    weather.utc_millis.clear();
    weather.pressure_mb = vec![1013.25; HOURS];
    weather.offset_minutes = vec![-300; HOURS];
    for hour in 0..HOURS {
        weather.utc_millis.push(start + hour as f64 * 3_600_000.0);
        let hour_of_day = (hour % 24) as f64;
        let day_of_year = (hour / 24) as f64;
        let declination =
            ((23.44 * PI) / 180.0) * ((2.0 * PI * (day_of_year - 80.0)) / 365.0).sin();
        let sin_elevation = latitude.sin() * declination.sin()
            + latitude.cos()
                * declination.cos()
                * (((hour_of_day - 12.0) * 15.0 * PI) / 180.0).cos();
        let cos_zenith = sin_elevation.max(0.0);
        let ghi = if cos_zenith > 0.0 {
            1000.0 * cos_zenith * (-0.09 / cos_zenith).exp()
        } else {
            0.0
        };
        weather.ghi_w_m2.push(ghi as f32);
        weather.dni_w_m2.push((ghi * 0.8) as f32);
        weather.dhi_w_m2.push((ghi * 0.2) as f32);
        let seasonal = -((2.0 * PI * (day_of_year - 20.0)) / 365.0).cos();
        let diurnal = -((2.0 * PI * (hour_of_day - 4.0)) / 24.0).cos();
        let temperature =
            options.mean_c + options.seasonal_c * seasonal + options.diurnal_c * diurnal;
        weather.dry_bulb_c.push(temperature as f32);
        weather.dew_point_c.push(if options.humid {
            (temperature - 4.0) as f32
        } else {
            0.0
        });
        weather
            .wind_speed_m_s
            .push(if options.humid { 2.0 } else { 0.0 });
    }
    weather.precip_mm = options.rain_mm_per_hour.map(|mm| vec![mm; HOURS]);
    weather
}

/// `siteForYear(siteFixture(), measuredYearFixture(options))`
fn site_in(options: Synthetic) -> Site {
    site_for_year(&fixture_site(), options.year, &synthetic_year(options))
}

/// A year of the given air temperatures, its hours sunless, still and dry on UTC
fn year_of(dry_bulb_c: Vec<f32>) -> WeatherYear {
    let hours = dry_bulb_c.len();
    WeatherYear {
        source: WeatherSourceId::OpenMeteo,
        utc_offset_hours: 0.0,
        irradiance_offset_ms: 0.0,
        closure_component: Default::default(),
        utc_millis: (0..hours).map(|hour| hour as f64 * 3_600_000.0).collect(),
        ghi_w_m2: vec![0.0; hours],
        dni_w_m2: vec![0.0; hours],
        dhi_w_m2: vec![0.0; hours],
        dry_bulb_c,
        dew_point_c: vec![0.0; hours],
        wind_speed_m_s: vec![0.0; hours],
        pressure_mb: vec![1013.25; hours],
        precip_mm: None,
        offset_minutes: vec![0; hours],
    }
}

/// Every hour of the year at one temperature
fn steady_year(temperature_c: f32) -> WeatherYear {
    year_of(vec![temperature_c; HOURS])
}

/// `new Float32Array(hours).fill(temperature)`
fn constant(temperature_c: f32, hours: usize) -> Vec<f32> {
    vec![temperature_c; hours]
}

/// A year at 5 C on the days `is_cold` names and 25 C on the rest
fn cold_spell(is_cold: impl Fn(usize) -> bool) -> WeatherYear {
    year_of(
        (0..HOURS)
            .map(|hour| if is_cold(hour / 24) { 5.0 } else { 25.0 })
            .collect(),
    )
}

/// A year whose every hour in month m, 1 to 12, reads 3m C, laid out with the month lengths
fn month_steps() -> WeatherYear {
    year_of(
        MONTH_LENGTH_DAYS
            .iter()
            .enumerate()
            .flat_map(|(month, &days)| std::iter::repeat_n(3.0 * (month + 1) as f32, days * 24))
            .collect(),
    )
}

/// `dailyMinimaFixture` from `src/recommend/testkit.ts`: thirty years of daily minima on an annual
/// cosine about `mean_c`, coldest on day index 20 north of the equator and warmest there south of
/// it, with the first `frost_years` of them swinging `dip_c` further, each day stored in `f32`
fn daily_minima_fixture(
    mean_c: f64,
    swing_c: f64,
    southern: bool,
    frost_years: usize,
    dip_c: f64,
) -> Vec<Vec<f32>> {
    (0..30)
        .map(|index| {
            let swing = swing_c + if index < frost_years { dip_c } else { 0.0 };
            (0..DAYS)
                .map(|day| {
                    let phase = (2.0 * PI * (day as f64 - 20.0)) / DAYS as f64;
                    let sign = if southern { -1.0 } else { 1.0 };
                    (mean_c - sign * swing * phase.cos()) as f32
                })
                .collect()
        })
        .collect()
}

/// A northern year's minima: -3 C through day `last_spring_day` and from day `first_fall_day`,
/// both one-based, and 12 C between
fn northern_frost_year(last_spring_day: usize, first_fall_day: usize) -> Vec<f32> {
    (1..=DAYS)
        .map(|day| {
            if day <= last_spring_day || day >= first_fall_day {
                -3.0
            } else {
                12.0
            }
        })
        .collect()
}

/// A southern year's minima: -3 C from day `first_fall_day` through day `last_spring_day`, a
/// winter in the middle of the calendar, and 12 C on the rest
fn southern_frost_year(first_fall_day: usize, last_spring_day: usize) -> Vec<f32> {
    (1..=DAYS)
        .map(|day| {
            if (first_fall_day..=last_spring_day).contains(&day) {
                -3.0
            } else {
                12.0
            }
        })
        .collect()
}

// Growing degree days, from `agronomy.test.ts`

#[test]
fn gdd_clips_the_daily_minimum_up_to_the_base_temperature() {
    // without the clipping this would be (0 + 20) / 2 - 10 = 0
    assert_eq!(gdd_day(0.0, 20.0, 10.0, None), 5.0);
}

#[test]
fn gdd_applies_the_upper_cutoff_to_the_daily_maximum() {
    assert_eq!(gdd_day(15.0, 40.0, 10.0, Some(30.0)), 12.5);
    assert_eq!(gdd_day(15.0, 40.0, 10.0, None), 17.5);
}

#[test]
fn gdd_never_returns_a_negative_accumulation() {
    // `toBe(0)` holds the sign too, and `Math.max(+0, 0)` is +0
    let gdd = gdd_day(-10.0, 2.0, 10.0, None);
    assert_eq!(gdd, 0.0);
    assert!(gdd.is_sign_positive());
}

// Chill models, from `agronomy.test.ts`

#[test]
fn chilling_hours_count_only_inside_the_band() {
    assert_eq!(chilling_hours(&constant(5.0, 100)), 100.0);
    assert_eq!(chilling_hours(&constant(-1.0, 100)), 0.0);
    assert_eq!(chilling_hours(&constant(8.0, 100)), 0.0);
}

#[test]
fn utah_units_give_warm_hours_negative_weight() {
    assert_close(utah_chill_units(&constant(5.0, 100)), 100.0, 0.005);
    assert_close(utah_chill_units(&constant(20.0, 100)), -100.0, 0.005);
    assert_close(utah_chill_units(&constant(14.0, 100)), 0.0, 0.005);
}

#[test]
fn the_dynamic_model_accumulates_portions_irreversibly() {
    let portions = dynamic_chill_portions(&constant(5.0, 1000));
    assert!(portions > 0.0);
    // a warm spell after accumulation can't destroy the stable fraction
    let mut with_warm_spell = constant(5.0, 1000);
    with_warm_spell.extend(constant(22.0, 200));
    assert!(dynamic_chill_portions(&with_warm_spell) >= portions * 0.99);
}

#[test]
fn the_three_chill_metrics_are_not_interconvertible() {
    let cold = constant(4.0, 1500);
    let mild: Vec<f32> = (0..1500)
        .map(|index| if index % 24 < 8 { 6.0 } else { 17.0 })
        .collect();
    let ratio = |series: &[f32]| chilling_hours(series) / dynamic_chill_portions(series).max(1e-6);
    // if the metrics were interconvertible these two ratios would agree
    assert!((ratio(&cold) - ratio(&mild)).abs() > 1.0);
}

// Frost exceedance curves, from `agronomy.test.ts`

/// The thirty years of `agronomy.test.ts`: year `y` freezes at -3 C before day index 100 + y and
/// after 290 - y, and holds 12 C between
fn thirty_frost_years() -> Vec<Vec<f32>> {
    (0..30)
        .map(|year| {
            (0..DAYS)
                .map(|day| {
                    if day < 100 + year || day > 290 - year {
                        -3.0
                    } else {
                        12.0
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn the_conservative_percentile_is_later_in_spring_and_earlier_in_autumn() {
    let curve = frost_exceedance_curve(&thirty_frost_years(), 0.0, false);
    assert!(curve.last_spring_freeze.p10 >= curve.last_spring_freeze.p50);
    assert!(curve.first_fall_freeze.p10 <= curve.first_fall_freeze.p50);
    assert!(curve.frost_free_days.p10 <= curve.frost_free_days.p50);
}

#[test]
fn every_frost_free_span_is_non_negative() {
    let curve = frost_exceedance_curve(&thirty_frost_years(), 0.0, false);
    for percentile in EXCEEDANCE_PERCENTILES {
        assert!(*curve.frost_free_days.at(percentile) >= 0.0);
        assert!(!curve.frost_free.at(percentile));
    }
    assert_eq!(curve.frost_years, 30);
}

/// Pune: no day of the thirty years at or below the threshold. The pick lands on the two sentinel
/// days, which would print as "frost ends around Jan 1 and returns around Dec 31", so a percentile
/// whose pick is the sentinel pair is marked `frost_free`
#[test]
fn a_record_with_no_frost_is_frost_free_at_every_percentile() {
    let curve = frost_exceedance_curve(&daily_minima_fixture(16.0, 8.0, false, 0, 0.0), 0.0, false);
    assert_eq!(curve.frost_years, 0);
    for percentile in EXCEEDANCE_PERCENTILES {
        assert!(curve.frost_free.at(percentile));
        assert_eq!(*curve.frost_free_days.at(percentile), 365.0);
    }
}

/// Melbourne: light frosts in some years, so the safest setting names a real pair that wraps the
/// year end and the usual one names none. The mark is per percentile for that reason
#[test]
fn a_southern_record_names_a_wrapped_pair_at_one_percentile_and_no_frost_at_another() {
    let curve = frost_exceedance_curve(&daily_minima_fixture(12.0, 8.0, true, 6, 5.0), 0.0, true);
    assert_eq!(curve.frost_years, 6);
    assert!(!curve.frost_free.p10);
    // the last spring frost falls in August and the first autumn one the following June
    assert!(curve.last_spring_freeze.p10 > curve.first_fall_freeze.p10);
    assert_eq!(
        curve.frost_free_days.p10,
        (curve.first_fall_freeze.p10 - curve.last_spring_freeze.p10 + 365.0) % 365.0
    );
    assert!(curve.frost_free_days.p10 > 300.0);
    for percentile in [
        ExceedancePercentile::P20,
        ExceedancePercentile::P30,
        ExceedancePercentile::P40,
        ExceedancePercentile::P50,
    ] {
        assert!(curve.frost_free.at(percentile));
        assert_eq!(*curve.frost_free_days.at(percentile), 365.0);
    }
}

// The site as it was in one measured year, from `site.test.ts`

/// The first frost curve's last spring freeze at the default percentile, as `site.test.ts` reads it
fn spring(site: &Site) -> f64 {
    *site.frost[0]
        .last_spring_freeze
        .at(DEFAULT_FROST_PERCENTILE)
}

/// The first frost curve's frost-free days at the default percentile
fn frost_free(site: &Site) -> f64 {
    *site.frost[0].frost_free_days.at(DEFAULT_FROST_PERCENTILE)
}

#[test]
fn a_year_reads_its_frost_dates_off_itself() {
    let cold = site_in(Synthetic {
        year: 2019,
        mean_c: 7.0,
        seasonal_c: 14.0,
        ..Synthetic::default()
    });
    let mild = site_in(Synthetic {
        year: 2020,
        mean_c: 11.0,
        seasonal_c: 12.0,
        ..Synthetic::default()
    });
    assert!(spring(&cold) > spring(&mild));
    assert!(frost_free(&cold) < frost_free(&mild));
    // one year is one sample, so the curve is the same two dates at every percentile
    let curve = &cold.frost[0];
    assert_eq!(curve.last_spring_freeze.p10, curve.last_spring_freeze.p50);
    assert_eq!(curve.first_fall_freeze.p10, curve.first_fall_freeze.p50);
}

#[test]
fn a_year_accumulates_the_heat_it_had() {
    let hot = site_in(Synthetic {
        mean_c: 13.0,
        ..Synthetic::default()
    });
    let cool = site_in(Synthetic {
        mean_c: 7.0,
        ..Synthetic::default()
    });
    assert!(hot.season_gdd.p20.base_10c > cool.season_gdd.p20.base_10c);
    assert!(hot.heat_days_above_30c > cool.heat_days_above_30c);
    assert_eq!(hot.normals.normals_period, "2021");
    assert!(hot.normals.monthly_mean_temp_c[6] > hot.normals.monthly_mean_temp_c[0]);
    assert!(hot.normals.monthly_max_temp_c[6] > hot.normals.monthly_min_temp_c[6]);
}

#[test]
fn a_year_balances_water_on_its_rain_and_on_the_normals_where_none_was_measured() {
    let base = fixture_site();
    let dry = site_in(Synthetic {
        rain_mm_per_hour: Some(0.0),
        ..Synthetic::default()
    });
    let wet = site_in(Synthetic {
        rain_mm_per_hour: Some(0.2),
        ..Synthetic::default()
    });
    let unknown = site_in(Synthetic::default());
    assert_eq!(dry.water_limitation.rainfall_mm, 0.0);
    assert!(dry.water_limitation.limited);
    assert_close(wet.water_limitation.rainfall_mm, 1752.0, 0.5);
    assert!(!wet.water_limitation.limited);
    assert_eq!(
        unknown.normals.monthly_precip_mm,
        base.normals.monthly_precip_mm
    );
    let normal = base
        .normals
        .monthly_precip_mm
        .iter()
        .fold(0.0, |total, value| total + value);
    assert_close(unknown.water_limitation.rainfall_mm, normal, 0.5);
}

#[test]
fn a_year_with_humidity_and_wind_works_its_thirst_out_by_penman_monteith() {
    let year = site_in(Synthetic::default());
    assert_eq!(year.water_limitation.method, Et0Method::Fao56PenmanMonteith);
    // a temperate year's reference evapotranspiration: a year with no diurnal swing gives about a
    // seventh of it
    assert!(year.water_limitation.reference_et_mm > 400.0);
    assert!(year.water_limitation.reference_et_mm < 1200.0);
}

#[test]
fn a_year_keeps_what_belongs_to_the_place() {
    let base = fixture_site();
    let year = site_in(Synthetic::default());
    assert_eq!(year.koppen_code, base.koppen_code);
    assert_eq!(year.soil, base.soil);
    assert_eq!(year.hardiness, base.hardiness);
    assert_eq!(year.location, base.location);
    assert_eq!(year.botanical_area, base.botanical_area);
}

// The models' edges and steady states, worked by hand

/// The highest `f32` at or below `edge` read as a double, which is where a reading at the edge
/// lands once it's stored, or the edge's own `f32` where that sits just below it
fn stored_at_or_below(edge: f64) -> f32 {
    let stored = edge as f32;
    if f64::from(stored) > edge {
        stored.next_down()
    } else {
        stored
    }
}

/// The Utah model's six band edges (Richardson, Seeley and Walker 1974). An hour at an edge weighs
/// as the band below it and the next `f32` up as the band above. An hour is an `f32` compared as
/// a double, so a reading of 2.4 or 9.1 stores just above its edge and weighs as the next band,
/// while 1.4, 12.4 and 15.9 store just below theirs and 18 is exact
#[test]
fn the_utah_bands_change_weight_at_each_edge() {
    let edges = [
        (1.4, 0.0, 0.5),
        (2.4, 0.5, 1.0),
        (9.1, 1.0, 0.5),
        (12.4, 0.5, 0.0),
        (15.9, 0.0, -0.5),
        (18.0, -0.5, -1.0),
    ];
    for (edge, at_edge, above) in edges {
        let stored = stored_at_or_below(edge);
        assert_eq!(utah_chill_units(&[stored]), at_edge, "at {edge}");
        assert_eq!(utah_chill_units(&[stored.next_up()]), above, "above {edge}");
    }
    let readings = [
        (1.4_f32, 0.0),
        (2.4, 1.0),
        (9.1, 0.5),
        (12.4, 0.5),
        (15.9, 0.0),
        (18.0, -0.5),
    ];
    for (reading, weight) in readings {
        assert_eq!(
            utah_chill_units(&[reading]),
            weight,
            "a reading of {reading}"
        );
    }
}

/// The chilling band from 0 C to `CHILL_CEILING_C` holds both its edges. A reading of the ceiling,
/// 7.2, stores as 7.1999998 and counts, and the next `f32` up, 7.2000003, doesn't. Minus zero is
/// zero, and the first `f32` below it is outside
#[test]
fn the_chilling_band_holds_both_its_edges() {
    let ceiling = CHILL_CEILING_C as f32;
    assert_eq!(chilling_hours(&[0.0, -0.0, ceiling]), 3.0);
    assert_eq!(
        chilling_hours(&[0.0_f32.next_down(), ceiling.next_up()]),
        0.0
    );
}

/// The Dynamic model at a constant 6 C, worked by hand from the published constants. At T = 279 K
/// the precursor's steady state is xs = (A0 / A1) exp((E1 - E0) / T) = 2.150863. It relaxes at
/// k1 = A1 exp(-E1 / T) = 0.0222115 an hour, so r = exp(-k1) = 0.978033 of the gap to xs is left
/// after each hour, and the transition moves f = K / (1 + K) = 0.959962 of the precursor on, with
/// ln K = 1.6 * 277 * 2 / 279. In a steady cycle of n hours, what a move leaves, p (1 - f),
/// relaxes back to the next peak p = xs - (xs - p (1 - f)) r^n, so
/// p = xs (1 - r^n) / (1 - (1 - f) r^n). The cycle is 28 hours, the n whose peak reaches 1 while
/// the hour before it stays below: p = 1.017921, and each move is p f = 0.977166 portions, 0.8376
/// a day. Well past the first cycle, any 28 hours in a row hold exactly one move. The first cycle
/// starts from no precursor, which n hours relax to xs (1 - r^n): 0.996039 after 28 and 1.021407
/// after 29. The first hour of a series only starts the count, so the first move, 1.021407 f =
/// 0.980512 portions, comes on a series' 30th hour
#[test]
fn the_dynamic_model_settles_into_a_hand_worked_cycle_at_a_constant_6_c() {
    let (e0, e1, a0, a1, slope, theta_m) = (4153.5, 12888.8, 139_500.0, 2.567e18, 1.6, 277.0);
    let kelvin: f64 = 279.0;
    let steady_state = (a0 / a1) * ((e1 - e0) / kelvin).exp();
    let left: f64 = (-(a1 * (-e1 / kelvin).exp())).exp();
    let transition = ((slope * theta_m * (kelvin - theta_m)) / kelvin).exp();
    let fraction = transition / (1.0 + transition);
    assert_close(steady_state, 2.150_863, 1e-6);
    assert_close(left, 0.978_033, 1e-6);
    assert_close(fraction, 0.959_962, 1e-6);

    let peak =
        |n: i32| steady_state * (1.0 - left.powi(n)) / (1.0 - (1.0 - fraction) * left.powi(n));
    let hour_before =
        |n: i32| steady_state - (steady_state - peak(n) * (1.0 - fraction)) * left.powi(n - 1);
    let period = (1..100)
        .find(|&n| peak(n) >= 1.0 && hour_before(n) < 1.0)
        .expect("a steady cycle");
    assert_eq!(period, 28);
    let moved = peak(period) * fraction;
    assert_close(peak(period), 1.017_921, 1e-6);
    assert_close(moved, 0.977_166, 1e-6);
    assert_close(24.0 * moved / 28.0, 0.8376, 1e-4);

    let from_none = |n: i32| steady_state * (1.0 - left.powi(n));
    assert_close(from_none(28), 0.996_039, 1e-6);
    assert_close(from_none(29), 1.021_407, 1e-6);
    assert_eq!(dynamic_chill_portions(&constant(6.0, 29)), 0.0);
    assert_close(
        dynamic_chill_portions(&constant(6.0, 30)),
        from_none(29) * fraction,
        1e-12,
    );
    assert_close(from_none(29) * fraction, 0.980_512, 1e-6);

    let warmed_up = 2000;
    let cycles = 10;
    let gained = dynamic_chill_portions(&constant(6.0, warmed_up + cycles * 28))
        - dynamic_chill_portions(&constant(6.0, warmed_up));
    assert_close(gained, cycles as f64 * moved, 1e-9);
}

/// Above about 13 C the precursor's steady state stays under the critical level of 1, so nothing
/// ever moves on. At 15 C, T = 288 K, xs = (A0 / A1) exp((E1 - E0) / 288) = 0.808522
#[test]
fn a_constant_warm_season_never_reaches_the_critical_level() {
    let steady_state = (139_500.0 / 2.567e18) * ((12888.8_f64 - 4153.5) / 288.0).exp();
    assert_close(steady_state, 0.808_522, 1e-6);
    assert_eq!(dynamic_chill_portions(&constant(15.0, 3000)), 0.0);
}

/// Three northern years with last spring frosts on days 100, 110 and 120 and first fall frosts on
/// 291, 281 and 271. With three years a pick's index is `Math.round(q * 2)`. Spring reads
/// q = 0.9 and 0.8 at the 10th and 20th percentiles, index 2, the latest spring, and 0.7, 0.6 and
/// 0.5 at the rest, index 1. Fall reads 1 - q, which rounds to index 0, the earliest fall, at the
/// 10th and 20th percentiles and to index 1 at the rest
#[test]
fn three_northern_years_give_known_freeze_days_at_each_percentile() {
    let years = [
        northern_frost_year(100, 291),
        northern_frost_year(110, 281),
        northern_frost_year(120, 271),
    ];
    let curve = frost_exceedance_curve(&years, 0.0, false);
    assert_eq!(curve.threshold_c, 0.0);
    assert_eq!(
        values(&curve.last_spring_freeze),
        [120.0, 120.0, 110.0, 110.0, 110.0]
    );
    assert_eq!(
        values(&curve.first_fall_freeze),
        [271.0, 271.0, 281.0, 281.0, 281.0]
    );
    assert_eq!(
        values(&curve.frost_free_days),
        [151.0, 151.0, 171.0, 171.0, 171.0]
    );
    assert_eq!(values(&curve.frost_free), [false; 5]);
    assert_eq!(curve.frost_years, 3);
}

/// Three southern years, each frozen from a first fall frost on day 131, 141 or 151 through a last
/// spring frost on day 260, 250 or 240. Read south, the year turns by 182 days, so spring covers
/// days 183 to 364 and fall covers day 365 and days 1 to 182, and the picks fall as they do in the
/// north. Each pair wraps the year end, so the conservative pair's frost-free days run from day
/// 260 past December to day 131: 365 - 260 + 131 = 236
#[test]
fn three_southern_years_give_known_freeze_days_at_each_percentile() {
    let years = [
        southern_frost_year(131, 260),
        southern_frost_year(141, 250),
        southern_frost_year(151, 240),
    ];
    let curve = frost_exceedance_curve(&years, 0.0, true);
    assert_eq!(
        values(&curve.last_spring_freeze),
        [260.0, 260.0, 250.0, 250.0, 250.0]
    );
    assert_eq!(
        values(&curve.first_fall_freeze),
        [131.0, 131.0, 141.0, 141.0, 141.0]
    );
    assert_eq!(
        values(&curve.frost_free_days),
        [236.0, 236.0, 256.0, 256.0, 256.0]
    );
    assert_eq!(values(&curve.frost_free), [false; 5]);
    assert_eq!(curve.frost_years, 3);
}

/// A year that never reaches the threshold keeps both sentinels, the turned year's first and last
/// days: 1 and 365 read north, 183 and 182 read south. Every percentile is marked frost free with
/// the whole year. In a stack where one year of three froze, the conservative pair at the 10th and
/// 20th percentiles is that year's, and the other three percentiles land on the sentinels
#[test]
fn a_year_with_no_frost_is_marked_frost_free_in_both_hemispheres() {
    let warm = vec![vec![12.0_f32; DAYS]];
    for (southern, spring, fall) in [(false, 1.0, 365.0), (true, 183.0, 182.0)] {
        let curve = frost_exceedance_curve(&warm, 0.0, southern);
        assert_eq!(values(&curve.last_spring_freeze), [spring; 5]);
        assert_eq!(values(&curve.first_fall_freeze), [fall; 5]);
        assert_eq!(values(&curve.frost_free), [true; 5]);
        assert_eq!(values(&curve.frost_free_days), [365.0; 5]);
        assert_eq!(curve.frost_years, 0);
    }

    let mixed = [
        vec![12.0; DAYS],
        northern_frost_year(120, 271),
        vec![12.0; DAYS],
    ];
    let curve = frost_exceedance_curve(&mixed, 0.0, false);
    assert_eq!(
        values(&curve.last_spring_freeze),
        [120.0, 120.0, 1.0, 1.0, 1.0]
    );
    assert_eq!(
        values(&curve.first_fall_freeze),
        [271.0, 271.0, 365.0, 365.0, 365.0]
    );
    assert_eq!(values(&curve.frost_free), [false, false, true, true, true]);
    assert_eq!(
        values(&curve.frost_free_days),
        [151.0, 151.0, 365.0, 365.0, 365.0]
    );
    assert_eq!(curve.frost_years, 1);
}

/// A sentinel sorts before a frost on the same day in spring and after it in fall, where a sort on
/// the day alone would keep the order the years came in. A year frozen on day 1 alone has a spring
/// frost on the sentinel's own day. Listed first, it still sorts after the warm year's sentinel,
/// so every spring pick, index 1 of 2, is the frost. A year frozen on day 365 alone, listed
/// second, sorts before the warm year's fall sentinel: the picks at index 0 are the frost, and
/// the 50th percentile's, index 1, is the sentinel
#[test]
fn a_sentinel_sorts_before_a_frost_on_its_day_in_spring_and_after_it_in_fall() {
    let warm = vec![12.0_f32; DAYS];
    let mut first_day = warm.clone();
    first_day[0] = -3.0;
    let mut last_day = warm.clone();
    last_day[DAYS - 1] = -3.0;

    let spring = frost_exceedance_curve(&[first_day, warm.clone()], 0.0, false);
    assert_eq!(values(&spring.last_spring_freeze), [1.0; 5]);
    assert_eq!(values(&spring.frost_free), [false; 5]);
    assert_eq!(values(&spring.frost_free_days), [364.0; 5]);
    assert_eq!(spring.frost_years, 1);

    let fall = frost_exceedance_curve(&[warm, last_day], 0.0, false);
    assert_eq!(values(&fall.first_fall_freeze), [365.0; 5]);
    assert_eq!(values(&fall.frost_free), [false, false, false, false, true]);
    assert_eq!(
        values(&fall.frost_free_days),
        [364.0, 364.0, 364.0, 364.0, 365.0]
    );
    assert_eq!(fall.frost_years, 1);
}

/// The default synthetic year's coldest hour each day is 04:00, at
/// 9 - 13 cos(2π (d - 20) / 365) - 6 = 3 - 13 cos(2π (d - 20) / 365) on day index d. That's at or
/// below 0 C while the cosine is at least 3/13, which holds within 77.7 days of day index 20:
/// through index 97 and again from 308, so the last spring frost is day 98 and the first fall
/// frost day 309. At or below -2.2 C needs a cosine of at least 0.4, within 67.3 days: days 88
/// and 319
#[test]
fn site_for_year_recomputes_what_the_year_decides_and_keeps_the_rest() {
    let base = fixture_site();
    let weather = synthetic_year(Synthetic::default());
    let year = site_for_year(&base, 2021, &weather);

    assert_eq!(year.koppen_code, base.koppen_code);
    assert_eq!(year.hardiness, base.hardiness);
    assert_eq!(year.soil, base.soil);
    assert_eq!(year.botanical_area, base.botanical_area);
    // nothing else of the place moved: the year with its six recomputed fields put back is the base
    let restored = Site {
        heat_days_above_30c: base.heat_days_above_30c,
        normals: base.normals.clone(),
        chill: base.chill,
        frost: base.frost.clone(),
        season_gdd: base.season_gdd,
        water_limitation: base.water_limitation.clone(),
        ..year.clone()
    };
    assert_eq!(restored, base);

    // one curve per threshold, each the year's own two dates at all five percentiles
    assert_eq!(year.frost.len(), 2);
    let expected = [(0.0, 98.0, 309.0), (-2.2, 88.0, 319.0)];
    for (curve, (threshold_c, spring, fall)) in year.frost.iter().zip(expected) {
        assert_eq!(curve.threshold_c, threshold_c);
        assert_eq!(values(&curve.last_spring_freeze), [spring; 5]);
        assert_eq!(values(&curve.first_fall_freeze), [fall; 5]);
        assert_eq!(values(&curve.frost_free_days), [fall - spring; 5]);
        assert_eq!(values(&curve.frost_free), [false; 5]);
        assert_eq!(curve.frost_years, 1);
    }
    assert_eq!(year.normals.normals_period, "2021");
    // one year has one pair of dates, so its season is the same at all five percentiles
    assert_eq!(values(&year.season_gdd), [year.season_gdd.p20; 5]);
    assert_eq!(year.season_gdd, season_gdd(&weather, &year.frost[0]));
    assert_eq!(year.chill, chill_accumulation(&weather));

    // the equator reads north, and south of it the same minima are read turned by half a year
    let mut equator = base.clone();
    equator.location.latitude_deg = 0.0;
    assert_eq!(site_for_year(&equator, 2021, &weather).frost, year.frost);
    let mut southern = base.clone();
    southern.location.latitude_deg = -42.37;
    let turned = site_for_year(&southern, 2021, &weather);
    let minima = daily_temperature(&weather).min_c;
    for (curve, threshold_c) in turned.frost.iter().zip(FROST_THRESHOLDS_C) {
        assert_eq!(
            *curve,
            frost_exceedance_curve(std::slice::from_ref(&minima), threshold_c, true)
        );
    }
    assert_ne!(turned.frost, year.frost);
}

// The two `f32` stores, and the edges of a short or long year

/// Each hour adds its 24th to the stored mean, and the store rounds to `f32` every time. At 1 C
/// each hour adds 0.041666, and the 24 roundings end one `f32` step above 1, at 1.0000001. The
/// doubles' own mean, 0.9999999999999996, would store as exactly 1. An hour past the 365th day is
/// added to the last day, so a year of 8784 hours at 3 C gives day index 364 a mean of 6
#[test]
fn the_daily_mean_rounds_through_f32_at_every_hour() {
    let daily = daily_temperature(&steady_year(1.0));
    assert_eq!(daily.mean_c.len(), DAYS);
    assert!(daily.mean_c.iter().all(|&mean| mean == 1.0 + f32::EPSILON));
    assert!(daily
        .min_c
        .iter()
        .chain(&daily.max_c)
        .all(|&extreme| extreme == 1.0));
    let in_doubles = (0..24).fold(0.0, |mean, _| mean + 1.0 / 24.0);
    assert_eq!(in_doubles as f32, 1.0);

    let long = daily_temperature(&year_of(vec![3.0; HOURS + 24]));
    assert_eq!(long.mean_c[DAYS - 2], 3.0);
    assert_eq!(long.mean_c[DAYS - 1], 6.0);
    assert_eq!((long.min_c[DAYS - 1], long.max_c[DAYS - 1]), (3.0, 3.0));
}

/// The degree-day curve keeps its running total as a double and stores each day's total. At a
/// constant 4.5 C on the 4.4 C base each day adds (4.5 + 4.5) / 2 - 4.4 = 0.09999999999999964,
/// and the 365 days sum to 36.500000000000234, which stores as 36.5. A total read back from the
/// `f32` store each day would end at 36.500015
#[test]
fn the_degree_day_curve_keeps_its_total_in_f64_and_stores_each_day_in_f32() {
    let curve = accumulated_gdd_curve(&steady_year(4.5), 4.4, None);
    let per_day = gdd_day(4.5, 4.5, 4.4, None);
    assert_eq!(per_day, 0.09999999999999964);
    let mut total = 0.0;
    let mut read_back = 0.0_f32;
    for (day, &stored) in curve.iter().enumerate() {
        total += per_day;
        read_back = (f64::from(read_back) + per_day) as f32;
        assert_eq!(stored, total as f32, "day index {day}");
    }
    assert_eq!(curve.len(), DAYS);
    assert_eq!(curve[DAYS - 1], 36.5);
    assert_ne!(read_back, 36.5);
}

/// A season's degree-days are the difference of two stored days of the curve. At a constant 35 C
/// the 10 C base holds the maximum to 30 C, so each day adds (35 + 30) / 2 - 10 = 22.5, which an
/// `f32` holds exactly, and the 200 days from day 101 through day 300 hold 4500. Read south, from a
/// last spring freeze on day 280 past December to a first fall freeze on day 100, the season is
/// the year's total less day 280's plus day 100's: 22.5 (365 - 280 + 100) = 4162.5. The 4.4 C base
/// adds 30.6 a day, which no `f32` holds, and reads the difference of the stored totals. A season
/// that starts and ends on one day holds nothing
#[test]
fn season_degree_days_read_the_stored_curve_both_ways_around_the_year() {
    let hot = steady_year(35.0);
    let curve = accumulated_gdd_curve(&hot, 4.4, None);
    let stored = |day: usize| f64::from(curve[day - 1]);

    let north = season_at_default(&hot, &frost_between(100.0, 300.0));
    assert_eq!(north.base_10c, 4500.0);
    assert_eq!(north.base_4c, stored(300) - stored(100));
    assert_close(north.base_4c, 30.6 * 200.0, 0.01);

    let south = season_at_default(&hot, &frost_between(280.0, 100.0));
    assert_eq!(south.base_10c, 4162.5);
    assert_eq!(south.base_4c, stored(365) - stored(280) + stored(100));

    let one_day = season_at_default(&hot, &frost_between(100.0, 100.0));
    assert_eq!((one_day.base_4c, one_day.base_10c), (0.0, 0.0));
}

/// The fixture curve's dates differ at each percentile: last spring freezes on days 130, 125, 120,
/// 115 and 110 and first fall freezes on 275, 280, 285, 290 and 295, so the seasons run 145 to 185
/// days. At a constant 35 C the 10 C base adds 22.5 a day
#[test]
fn each_percentile_counts_its_season_between_its_own_two_dates() {
    let hot = steady_year(35.0);
    let frost = fixture_site().frost[0];
    let seasons = season_gdd(&hot, &frost);
    assert_eq!(
        values(&seasons).map(|season| season.base_10c),
        [145.0, 155.0, 165.0, 175.0, 185.0].map(|days| 22.5 * days)
    );
    let curve = accumulated_gdd_curve(&hot, 4.4, None);
    let stored = |day: &f64| f64::from(curve[*day as usize - 1]);
    for percentile in EXCEEDANCE_PERCENTILES {
        assert_eq!(
            seasons.at(percentile).base_4c,
            stored(frost.first_fall_freeze.at(percentile))
                - stored(frost.last_spring_freeze.at(percentile))
        );
    }
}

/// A year of 100 days leaves day indices 100 to 364 with no hours, so their minimum stays
/// infinite, and so do their degree-days and the curve from day index 100 on. A season inside
/// those days is infinity less infinity, which `Math.max` keeps as NaN where `f64::max` would read
/// 0, and JSON writes the NaN as null. A season that ends in them is infinite. The curve of no
/// years names day 0 for both freezes, and a season from day 0 to day 0 reads 0
#[test]
fn a_short_year_reads_season_degree_days_as_the_typescript_does() {
    let short = year_of(vec![20.0; 100 * 24]);
    let curve = accumulated_gdd_curve(&short, 4.4, None);
    assert!(curve[99].is_finite());
    assert!(curve[100..].iter().all(|&total| total == f32::INFINITY));
    let inside = season_at_default(&short, &frost_between(150.0, 250.0));
    assert!(inside.base_4c.is_nan());
    let written = serde_json::to_value(inside).expect("a season's degree-days write");
    assert_eq!(written["base4C"], Value::Null);
    let ending = season_at_default(&short, &frost_between(50.0, 200.0));
    assert_eq!(ending.base_4c, f64::INFINITY);

    let none = frost_exceedance_curve(&[], 0.0, false);
    assert_eq!(values(&none.last_spring_freeze), [0.0; 5]);
    assert_eq!(values(&none.first_fall_freeze), [0.0; 5]);
    assert_eq!(values(&none.frost_free_days), [0.0; 5]);
    assert_eq!(values(&none.frost_free), [false; 5]);
    assert_eq!(none.frost_years, 0);
    let season = season_at_default(&steady_year(20.0), &none);
    assert_eq!(season.base_4c, 0.0);
}

/// The chill season follows the hemisphere the temperatures name. A year at 5 C from November 1
/// through February 28 and 25 C on the rest is warmer from June to August, so it reads north, and
/// its season is exactly the 120 days of the cold spell: 2880 hours, each a chilling hour and a
/// whole Utah unit. Cold from May 1 through August 31 instead reads south, with 123 days and 2952
/// hours. A year at one temperature has no warmer half and reads north
#[test]
fn the_chill_season_follows_the_hemisphere_the_temperatures_name() {
    let north = cold_spell(|day| !(59..304).contains(&day));
    assert!(is_northern_hemisphere(&north));
    let chill = chill_accumulation(&north);
    assert_eq!(
        (chill.season_start, chill.season_end),
        (
            f64::from(CHILL_SEASON_NORTH.start),
            f64::from(CHILL_SEASON_NORTH.end)
        )
    );
    assert_eq!((chill.season_start, chill.season_end), (305.0, 59.0));
    assert_eq!(chill.chilling_hours, 2880.0);
    assert_eq!(chill.utah_chill_units, 2880.0);
    assert!(chill.dynamic_chill_portions > 0.0);

    let south = cold_spell(|day| (120..243).contains(&day));
    assert!(!is_northern_hemisphere(&south));
    let chill = chill_accumulation(&south);
    assert_eq!(
        (chill.season_start, chill.season_end),
        (
            f64::from(CHILL_SEASON_SOUTH.start),
            f64::from(CHILL_SEASON_SOUTH.end)
        )
    );
    assert_eq!((chill.season_start, chill.season_end), (121.0, 243.0));
    assert_eq!(chill.chilling_hours, 2952.0);
    assert_eq!(chill.utah_chill_units, 2952.0);

    assert!(is_northern_hemisphere(&steady_year(5.0)));
}

/// Heat days count the threshold itself. In the year whose month m reads 3m C, October reads
/// 30 C, November 33 C and December 36 C, so 31 + 30 + 31 = 92 days reach 30 C, 61 reach 30.5 C
/// and 31 reach 36 C
#[test]
fn heat_days_count_the_threshold_itself() {
    let year = month_steps();
    assert_eq!(heat_days_above(&year, 30.0), 92);
    assert_eq!(heat_days_above(&year, 30.5), 61);
    assert_eq!(heat_days_above(&year, 36.0), 31);
    assert_eq!(heat_days_above(&year, 36.5), 0);
}

/// A year's normals bin its days by month and its hours by the month of their day. In the year
/// whose month m reads 3m C every hour, each month's mean, minimum and maximum is 3m, since 24
/// adds of 3m / 24 store back to exactly 3m for every m from 1 to 12. A GHI of 100 W/m2 every hour
/// is 2400 Wh/m2 a day, and 2400 * 3600 * 0.45 * 4.57 / 1e6 = 17.76816 mol/m2 a day. Rain of
/// 0.1 mm every hour is 74.4 mm in January's 744 hours and 67.2 mm in February's 672. With no rain
/// column the base normals' rain stands
#[test]
fn a_years_normals_bin_its_days_by_month_and_its_hours_by_their_day() {
    let base = fixture_site().normals;
    let mut weather = month_steps();
    weather.ghi_w_m2 = vec![100.0; HOURS];
    weather.precip_mm = Some(vec![0.1; HOURS]);
    let daily = daily_temperature(&weather);
    let normals = normals_of_year(&base, &weather, &daily, 2019, 7.0);

    let steps: Vec<f64> = (1..=12).map(|month| 3.0 * f64::from(month)).collect();
    assert_eq!(normals.monthly_mean_temp_c, steps);
    assert_eq!(normals.monthly_min_temp_c, steps);
    assert_eq!(normals.monthly_max_temp_c, steps);
    let dli = mol_per_m2_from_wh_per_m2(2400.0, PAR_FRACTION_DEFAULT);
    assert_close(dli, 17.76816, 1e-9);
    assert_eq!(normals.monthly_mean_dli_mol_m2_day, vec![dli; 12]);
    for (rain, days) in normals.monthly_precip_mm.iter().zip(MONTH_LENGTH_DAYS) {
        assert_close(*rain, 0.1 * 24.0 * days as f64, 1e-4);
    }
    assert_eq!(normals.heat_days_above_30c, 7.0);
    assert_eq!(normals.normals_period, "2019");
    assert_eq!(normals.source, weather.source);

    weather.precip_mm = None;
    let unmeasured = normals_of_year(&base, &weather, &daily, 2019, 7.0);
    assert_eq!(unmeasured.monthly_precip_mm, base.monthly_precip_mm);
}

/// A year with no humidity falls back to Hargreaves-Samani, and the site's water limitation names
/// the weather source in its reason as `et0MethodFor` words it. The rain is the normals', 985 mm
#[test]
fn the_site_water_limitation_names_its_fallback_when_the_year_has_no_humidity() {
    let base = fixture_site();
    let dry_air = synthetic_year(Synthetic {
        humid: false,
        ..Synthetic::default()
    });
    let limitation = site_water_limitation(
        &base.location,
        base.elevation_m,
        &base.soil,
        &base.normals,
        &dry_air,
    );
    assert_eq!(limitation.method, Et0Method::HargreavesSamani);
    assert_eq!(
        limitation.fallback_reason.as_deref(),
        Some("open-meteo supplies no humidity, so reference ET falls back to Hargreaves-Samani")
    );
    assert_eq!(limitation.rainfall_mm, 985.0);
}

/// The site's water limitation is the water module's chain on the year: its days at the site's
/// latitude and height, the reference ET by the method the year supports, and the balance on the
/// normals' rain and the site's soil. The height reaches FAO-56's clear-sky radiation, so the
/// same year works out a different reference ET at 2000 m than at sea level
#[test]
fn the_site_water_limitation_is_the_water_chain_at_the_sites_height() {
    let base = fixture_site();
    let weather = synthetic_year(Synthetic::default());
    let series = HourlySeries::from(&weather);
    let at_height = |elevation_m: Option<f64>| {
        site_water_limitation(
            &base.location,
            elevation_m,
            &base.soil,
            &base.normals,
            &weather,
        )
    };
    let chain = |elevation_m: Option<f64>| {
        let days = daily_weather_from_tmy(&series, base.location.latitude_deg, elevation_m);
        water_limitation_of(&WaterLimitationInput {
            et0: reference_et(&days, Et0Method::Fao56PenmanMonteith, None, None),
            monthly_precip_mm: base.normals.monthly_precip_mm.clone(),
            texture: base.soil.texture_class,
            soil_depth_m: base.soil.effective_depth_m,
        })
    };
    for elevation_m in [None, base.elevation_m, Some(2000.0)] {
        assert_eq!(at_height(elevation_m), chain(elevation_m));
    }
    assert_ne!(
        at_height(Some(2000.0)).reference_et_mm,
        at_height(None).reference_et_mm
    );
}
