//! The water balance held to FAO-56's own worked examples and tables, and to the arithmetic of
//! `src/data/water.ts` it was ported from.
//!
//! FAO-56 is Allen et al. 1998, Irrigation and Drainage Paper 56, read from FAO's site: chapter 3
//! at https://www.fao.org/4/x0490e/x0490e07.htm, chapter 4 at
//! https://www.fao.org/4/x0490e/x0490e08.htm and Annex 2 at
//! https://www.fao.org/4/x0490e/x0490e0j.htm. A worked example's inputs are the figures the page
//! prints, and each step is asserted to the precision the page prints it, half a unit in its last
//! digit. Where the page carried a step's input unrounded, so its own printed inputs can't
//! reproduce its printed result, the comment says so and the step is chained from the port's own
//! figure or left out. A table row is quoted with its cells joined by ` | `, and Greek letters,
//! which the page sets in the Symbol font, are written as the page displays them.
//!
//! Every other expected figure is the TypeScript's own arithmetic on the test's inputs, or a
//! property the model fixes. Whether the Rust and the TypeScript agree to the last digit is the
//! parity test's claim

use agv_agro::water::{
    atmospheric_pressure_kpa, canopy_cover_from_lai, clear_sky_radiation_mj_m2_day,
    daily_rainfall_from_normals, daily_weather_from_tmy, describe_water_limitation, dual_kc_at,
    effective_root_depth_m, et0_for_day, et0_method_for, et0_method_label,
    extraterrestrial_radiation_mj_m2_day, hargreaves_samani_et0_mm, millimeter_band,
    net_radiation_mj_m2_day, panel_rain_split, penman_monteith_et0_mm,
    psychrometric_constant_kpa_per_c, reference_et, run_water_balance, runoff_capture_claim,
    saturation_vapor_pressure_kpa, shade_benefit_scale, shade_benefit_status_of,
    shade_shortwave_factors, slope_saturation_vapor_pressure_kpa_per_c, soil_water_capacity,
    solar_declination_rad, stage_calendar_for, stage_split_claim, sunset_hour_angle_rad,
    texture_water_claim, tracker_rain_note, water_limitation_of, wind_speed_at_2m, BalanceDay,
    BalanceOptions, BedRain, DailyWeather, DripCrossing, DripSide, DualKc, Et0Method,
    Et0MethodChoice, GrowthStage, HourlySeries, ReferenceEt, RunoffCapture, SoilTexture,
    StageCalendar, StageSplit, WaterLimitation, WaterLimitationInput, EVAPORABLE_OVER_AVAILABLE,
    INITIAL_CANOPY_COVER, KC_MAX, KC_MIN, SENESCENT_COVER_SHARE, SITE_REFERENCE_DEPLETION_FRACTION,
    SURFACE_EVAPORATION_DEPTH_M, TMY_WIND_HEIGHT_M, WATER_LIMITED_INDEX,
};
use agv_agro::{banded, interval, Cited, IntervalKind, UncertaintySource};
use serde::Serialize;
use serde_json::{json, Value};

const HOURS: usize = 8760;

const TEXTURES: [(SoilTexture, &str); 11] = [
    (SoilTexture::Sand, "sand"),
    (SoilTexture::LoamySand, "loamy-sand"),
    (SoilTexture::SandyLoam, "sandy-loam"),
    (SoilTexture::Loam, "loam"),
    (SoilTexture::SiltLoam, "silt-loam"),
    (SoilTexture::Silt, "silt"),
    (SoilTexture::ClayLoam, "clay-loam"),
    (SoilTexture::SiltyClayLoam, "silty-clay-loam"),
    (SoilTexture::SandyClay, "sandy-clay"),
    (SoilTexture::SiltyClay, "silty-clay"),
    (SoilTexture::Clay, "clay"),
];

/// Within half a unit of the last digit the page prints, plus a hair for the printed figure's own
/// binary representation
fn assert_printed(actual: f64, printed: f64, decimals: i32) {
    let half_unit = 0.5 * 10f64.powi(-decimals);
    assert!(
        (actual - printed).abs() <= half_unit + 1e-12,
        "{actual} doesn't print as {printed} at {decimals} decimals"
    );
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

fn assert_writes<T: Serialize + std::fmt::Debug>(value: T, name: &str) {
    assert_eq!(
        serde_json::to_value(&value).expect("serializes"),
        name,
        "{value:?}"
    );
}

// FAO-56's worked examples and tables

/// FAO-56 Example 2, "Determination of atmospheric parameters", at "an elevation of 1800 m": "The
/// average value of the atmospheric pressure is 81.8 kPa. The psychrometric constant, γ, is 0.054
/// kPa/°C."
#[test]
fn example_2_pressure_and_psychrometric_constant_at_1800_m() {
    assert_printed(atmospheric_pressure_kpa(1800.0), 81.8, 1);
    // "From Eq. 8: | γ = 0.665 10-3 (81.8) ="
    assert_printed(psychrometric_constant_kpa_per_c(81.8), 0.054, 3);
}

/// FAO-56 Example 3, "Determination of mean saturation vapour pressure", for a day of "24.5 and
/// 15°C"
#[test]
fn example_3_saturation_vapor_pressure_of_a_day() {
    // "From Eq. 11 | e°(Tmax) = 0.6108 exp[17.27(24.5)/(24.5 + 237.3)] | 3.075 | kPa"
    let at_max = saturation_vapor_pressure_kpa(24.5);
    assert_printed(at_max, 3.075, 3);
    // "From Eq. 11 | e°(Tmin) = 0.6108 exp[17.27(15)/(15 + 237.3)] | 1.705 | kPa"
    let at_min = saturation_vapor_pressure_kpa(15.0);
    assert_printed(at_min, 1.705, 3);
    // "From Eq. 12 | es = (3.075 + 1.705)/2 | 2.39 | kPa"
    assert_printed((at_max + at_min) / 2.0, 2.39, 2);
    // "Note that for temperature 19.75°C (which is Tmean). e°(T) = | 2.30 | kPa"
    assert_printed(saturation_vapor_pressure_kpa(19.75), 2.30, 2);
}

/// FAO-56 Annex 2, Table 2.3 "Saturation vapour pressure (e°(T)) for different temperatures (T)"
/// and Table 2.4 "Slope of vapour pressure curve (Δ) for different temperatures (T)", at three
/// temperatures across the tables
#[test]
fn annex_2_saturation_vapor_pressure_and_slope_tables() {
    // the rows "1.0 | 0.657", "20.0 | 2.338" and "40.0 | 7.376" of Table 2.3, and "1.0 | 0.047",
    // "20.0 | 0.145" and "40.0 | 0.393" of Table 2.4
    for (temp_c, saturation_kpa, slope_kpa_per_c) in [
        (1.0, 0.657, 0.047),
        (20.0, 2.338, 0.145),
        (40.0, 7.376, 0.393),
    ] {
        assert_printed(saturation_vapor_pressure_kpa(temp_c), saturation_kpa, 3);
        assert_printed(
            slope_saturation_vapor_pressure_kpa_per_c(temp_c),
            slope_kpa_per_c,
            3,
        );
    }
}

/// FAO-56 Annex 2, Table 2.1 "Atmospheric pressure (P) for different altitudes (z)" and Table 2.2
/// "Psychometric constant (γ) for different altitudes (z)", the page's spelling, at their rows
/// "1000 | 90.0" and "1000 | 0.060"
#[test]
fn annex_2_pressure_and_psychrometric_tables_at_1000_m() {
    let pressure = atmospheric_pressure_kpa(1000.0);
    assert_printed(pressure, 90.0, 1);
    assert_printed(psychrometric_constant_kpa_per_c(pressure), 0.060, 3);
}

/// FAO-56 Example 8, "Determination of extraterrestrial radiation": "Determine the extraterrestrial
/// radiation (Ra) for 3 September at 20°S."
#[test]
fn example_8_extraterrestrial_radiation_at_20_south() {
    // "From Table 2.5: | The number of day in the year, J = | 246 | days", the zero-based day 245
    let day = 245.0;
    // "From Eq. 24 | δ = 0.409 sin(2π (246)/365 - 1.39) = | 0.120 | rad"
    assert_printed(solar_declination_rad(day), 0.120, 3);
    // "From Eq. 25: | ωs = arccos[-tan(-0.35)tan(0.120)] = | 1.527 | rad"
    assert_printed(sunset_hour_angle_rad(-20.0, day), 1.527, 3);
    // "The extraterrestrial radiation is 32.2 MJ m-2 day-1."
    assert_printed(extraterrestrial_radiation_mj_m2_day(-20.0, day), 32.2, 1);
}

/// FAO-56 Examples 10 to 12, Rio de Janeiro "at a latitude of 22°54'S" in May: Example 10's
/// extraterrestrial radiation, then Example 11's clear-sky and longwave radiation and Example 12's
/// net radiation from the figures they print
#[test]
fn examples_10_to_12_radiation_at_rio_in_may() {
    // Example 10: "for 15 May, the day in the year (J) = | 135", "latitude = 22°54'S = 22.90°S" and
    // "From Eq. 21 or Table 2.6: | Ra = | 25.1"
    assert_printed(extraterrestrial_radiation_mj_m2_day(-22.90, 134.0), 25.1, 1);
    // Example 11: "From Eq. 36: | Rso = 0.75 Ra = 0.75. 25.1 = | 18.8 | MJ m-2 day-1", which is
    // equation 37 at sea level
    assert_printed(clear_sky_radiation_mj_m2_day(25.1, 0.0), 18.8, 1);
    // Example 11: "a mean monthly daily maximum and minimum air temperature of 25.1 and 19.1°C and a
    // vapour pressure of 2.1 kPa were recorded in May", with "From Example 10: | Rs = | 14.5"
    let day = DailyWeather {
        day_index: 134,
        t_max_c: 25.1,
        t_min_c: 19.1,
        t_mean_c: (25.1 + 19.1) / 2.0,
        actual_vapor_pressure_kpa: Some(2.1),
        wind_speed_2m_m_s: None,
        solar_radiation_mj_m2_day: 14.5,
        extraterrestrial_mj_m2_day: 25.1,
        clear_sky_radiation_mj_m2_day: 18.8,
        pressure_kpa: atmospheric_pressure_kpa(0.0),
    };
    // with no shortwave let through, net radiation is the outgoing longwave alone. Example 11: "The
    // net longwave radiation is 3.5 MJ m-2 day-1."
    assert_printed(-net_radiation_mj_m2_day(&day, 0.0), 3.5, 1);
    // Example 12: "The net radiation is 7.6 MJ m-2 day-1." Its "Rns = (1 - 0.23) Rs = | 11.1" is
    // 0.77 times Example 10's unrounded Rs: times the printed 14.5 it's 11.165, which prints as
    // 11.2, so that step isn't asserted alone
    assert_printed(net_radiation_mj_m2_day(&day, 1.0), 7.6, 1);
}

/// FAO-56 Example 14, "Adjusting wind speed data to standard height", "from a measured wind speed
/// of 3.2 m/s at 10 m above the soil surface"
#[test]
fn example_14_wind_at_two_meters() {
    // "Conversion factor = 4.87/ln (67.8 (10) - 5.42) = | 0.75"
    assert_printed(wind_speed_at_2m(1.0, TMY_WIND_HEIGHT_M), 0.75, 2);
    // "The wind speed at 2 m above the soil surface is 2.4 m/s."
    assert_printed(wind_speed_at_2m(3.2, 10.0), 2.4, 1);
    // and a wind measured at 2 m passes through
    assert_eq!(wind_speed_at_2m(3.2, 2.0), 3.2);
}

/// FAO-56 Example 18, "Determination of ETo with daily data", "measured on 6 July in Uccle
/// (Brussels, Belgium) located at 50°48'N and at 100 m above sea level"
#[test]
fn example_18_daily_eto_at_uccle() {
    // "Wind speed measured at 10 m height = | 10 | km/h", then "At standard height, u2 = 0.748
    // (2.78) = | 2,078 | m/s", the page's decimal comma
    assert_printed(wind_speed_at_2m(1.0, 10.0), 0.748, 3);
    assert_printed(wind_speed_at_2m(10.0 / 3.6, 10.0), 2.078, 3);
    // "From Eq. 7, for: | altitude = | 100 | m | - | P = | 100.1 | kPa"
    assert_printed(atmospheric_pressure_kpa(100.0), 100.1, 1);
    // "From Eq. 13, for: | Tmean = | 16.9 | °C | Δ = | 0.122 | kPa/°C"
    assert_printed(slope_saturation_vapor_pressure_kpa_per_c(16.9), 0.122, 3);
    // "From Eq. 8, for: | P = | 100.1 | kPa | γ = | 0.0666 | kPa/°C"
    assert_printed(psychrometric_constant_kpa_per_c(100.1), 0.0666, 4);
    // "e°(Tmax) = | 2.564 | kPa", "e°(Tmin) = | 1.431 | kPa", and "es = (2.564 + 1.431) = | 1.997 |
    // kPa", where the page leaves the halving out of the formula and does it
    let at_max = saturation_vapor_pressure_kpa(21.5);
    let at_min = saturation_vapor_pressure_kpa(12.3);
    assert_printed(at_max, 2.564, 3);
    assert_printed(at_min, 1.431, 3);
    assert_printed((at_max + at_min) / 2.0, 1.997, 3);
    // "Month 7, Day = 6 | J = | 187" and "From Eq. 21: | Latitude = 50°48'N = | 50.80 | °N | J = |
    // 187 | - | Ra = | 41.09 | MJ m-2 day-1"
    assert_printed(extraterrestrial_radiation_mj_m2_day(50.80, 186.0), 41.09, 2);
    // "From Eq. 37 | Rso = (0.75 +2(100)/100000) 41.09 = | 30.90 | MJ m-2 day-1"
    assert_printed(clear_sky_radiation_mj_m2_day(41.09, 100.0), 30.90, 2);

    // the day as the page prints it, with "ea = [1.431 (0.84) + 2.564 (0.63)]/2 = | 1.409 | kPa"
    // and "Rs = [0.25 + 0.50 (0.57)] 41.09 | 22.07 | MJ m-2 day-1"
    let day = DailyWeather {
        day_index: 186,
        t_max_c: 21.5,
        t_min_c: 12.3,
        t_mean_c: 16.9,
        actual_vapor_pressure_kpa: Some(1.409),
        wind_speed_2m_m_s: Some(2.078),
        solar_radiation_mj_m2_day: 22.07,
        extraterrestrial_mj_m2_day: 41.09,
        clear_sky_radiation_mj_m2_day: 30.90,
        pressure_kpa: 100.1,
    };
    // "From Eq. 39 | Rnl = 34.76(0.17)0.61 = | 3.71 | MJ m-2 day-1"
    assert_printed(-net_radiation_mj_m2_day(&day, 0.0), 3.71, 2);
    // "From Eq. 40 | Rn = (17.00 - 3.71) = | 13.28 | MJ m-2 day-1". The page's "Rns = 0.77 (22.07)
    // = | 17.00" is 0.77 times an Rs it carried unrounded, since 0.77 times the printed 22.07 is
    // 16.99, so that step isn't asserted alone
    assert_printed(net_radiation_mj_m2_day(&day, 1.0), 13.28, 2);
    // "ETo (Eq. 6) = 2.81 + 1.07 = 3.88 ≈ | 3.9 | mm/day" and "The grass reference
    // evapotranspiration is 3.9 mm/day."
    assert_printed(penman_monteith_et0_mm(&day, 1.0), 3.88, 2);
    assert_printed(
        et0_for_day(&day, Et0Method::Fao56PenmanMonteith, 1.0),
        3.9,
        1,
    );
}

/// FAO-56 Example 20, "Determination of ETo with missing data": July "near Lyon, France (45°43'N,
/// altitude 200 m)", with nothing recorded but the monthly mean maximum and minimum temperature
#[test]
fn example_20_missing_data_at_lyon() {
    // "For Day 15, Month = July, J = | 196", "Latitude = 45°43'N = | 45.72 | °N | Then: | Ra = |
    // 40.55 | MJ m-2 day-1"
    let ra = extraterrestrial_radiation_mj_m2_day(45.72, 195.0);
    assert_printed(ra, 40.55, 2);
    // "Rso = (0.75 + 2 (200)/100000) 40.55 = | 30.58 | MJ m-2 day-1". The page multiplied its
    // unrounded Ra, since 0.754 times the printed 40.55 is 30.57, so this chains from the port's
    // own Ra
    assert_printed(clear_sky_radiation_mj_m2_day(ra, 200.0), 30.58, 2);
    // "Tmean = (26.6+14.8)/2 = | 20.7 | °C" and "Eq. 13: | Δ = | 0.150 | kPa/°C"
    assert_printed(slope_saturation_vapor_pressure_kpa_per_c(20.7), 0.150, 3);
    // "Altitude = | 200 | m | Eq. 8: | γ = | 0.066 | kPa/°C"
    let pressure = atmospheric_pressure_kpa(200.0);
    assert_printed(psychrometric_constant_kpa_per_c(pressure), 0.066, 3);
    // "Assume (Eq. 48): | Tdew ≈ Tmin = | 14.8 | °C", then "ea = | 1.68 | kPa", "e°(Tmax) = | 3.48 |
    // kPa" and "es = (3.48+1.68)/2 = | 2.58 | kPa"
    let ea = saturation_vapor_pressure_kpa(14.8);
    assert_printed(ea, 1.68, 2);
    assert_printed(saturation_vapor_pressure_kpa(26.6), 3.48, 2);
    assert_printed(
        (saturation_vapor_pressure_kpa(26.6) + saturation_vapor_pressure_kpa(14.8)) / 2.0,
        2.58,
        2,
    );

    // "Estimation of wind speed: 2 m/s is used as a temporary estimate." and "Rs = 0.55 Ra = 0.55
    // (40.55) = | 22.29 | MJ m-2 day-1"
    let day = DailyWeather {
        day_index: 195,
        t_max_c: 26.6,
        t_min_c: 14.8,
        t_mean_c: 20.7,
        actual_vapor_pressure_kpa: Some(ea),
        wind_speed_2m_m_s: Some(2.0),
        solar_radiation_mj_m2_day: 22.29,
        extraterrestrial_mj_m2_day: 40.55,
        clear_sky_radiation_mj_m2_day: 30.58,
        pressure_kpa: pressure,
    };
    // "Rns = 0.77 (22.29) = | 17.16 | MJ m-2 day-1"
    assert_printed(
        net_radiation_mj_m2_day(&day, 1.0) - net_radiation_mj_m2_day(&day, 0.0),
        17.16,
        2,
    );
    // "Rnl = 36.65 (0.16) 0.63 = | 3.68 | MJ m-2 day-1"
    assert_printed(-net_radiation_mj_m2_day(&day, 0.0), 3.68, 2);
    // "Rn = (17.16-3.68) = | 13.48 | MJ m-2 day-1"
    assert_printed(net_radiation_mj_m2_day(&day, 1.0), 13.48, 2);
    // with the humidity left out, net radiation takes equation 48's dewpoint at Tmin on its own,
    // which is this example's assumption
    let unmeasured = DailyWeather {
        actual_vapor_pressure_kpa: None,
        ..day
    };
    assert_printed(net_radiation_mj_m2_day(&unmeasured, 1.0), 13.48, 2);
    // "ETo = (3.17 + 1.39) = | 4.56 | mm/day" and "The estimated grass reference evapotranspiration
    // is 4.6 mm/day."
    assert_printed(penman_monteith_et0_mm(&day, 1.0), 4.56, 2);
    // "In comparison, the Hargreaves equation (Equation 52) predicts ETo = 5.0 mm/day"
    assert_printed(hargreaves_samani_et0_mm(&day, 1.0), 5.0, 1);
    assert_printed(et0_for_day(&day, Et0Method::HargreavesSamani, 1.0), 5.0, 1);
}

// The root-zone balance

/// A day whose crop draws exactly 6 mm: a basal coefficient at `KC_MAX` leaves equation 71 no
/// room for soil evaporation, and 1.2 times 5 is exactly 6 in binary
fn thirsty_day(rainfall_mm: f64) -> BalanceDay {
    BalanceDay {
        et0_mm: 5.0,
        rainfall_mm,
        irrigation_mm: 0.0,
        kcb: KC_MAX,
        canopy_cover_fraction: 1.0,
    }
}

/// p = 0.5, so the readily available water is half the total
fn half_drawn(total_available_water_mm: f64, auto_irrigate: bool) -> BalanceOptions {
    BalanceOptions {
        total_available_water_mm,
        depletion_fraction: 0.5,
        total_evaporable_mm: 20.0,
        readily_evaporable_mm: 9.0,
        auto_irrigate,
    }
}

/// With no water coming in, ET draws the root zone down to its total available water. Nine days
/// of 6 mm leave it 48 mm down, under the 50 mm readily available, and every day from the tenth,
/// which starts 54 mm down, is a stress day. Stress closes the rest geometrically, so the year's
/// actual ET is the 100 mm the zone held
#[test]
fn a_dry_year_drains_the_root_zone_and_counts_stress_past_the_readily_available_water() {
    let run = run_water_balance(&vec![thirsty_day(0.0); 365], &half_drawn(100.0, false));
    assert_eq!(run.stress_days, 365 - 9);
    assert_eq!(run.crop_et_mm, 6.0 * 365.0);
    assert!(
        (run.actual_et_mm - 100.0).abs() < 1e-9,
        "{}",
        run.actual_et_mm
    );
    assert_eq!(run.deficit_mm, run.crop_et_mm - run.actual_et_mm);
    assert_eq!(run.deficit_fraction, run.deficit_mm / run.crop_et_mm);
    assert_eq!(run.rainfall_mm, 0.0);
    assert_eq!(run.irrigation_mm, 0.0);
}

/// Rain equal to each day's demand puts back exactly what the day drew, so the root zone never
/// leaves field capacity: no stress, no deficit and nothing for automatic irrigation to top up.
/// A dry spell after it then stresses on its tenth day, as one from a full profile does
#[test]
fn rain_matching_demand_keeps_depletion_and_deficit_at_zero() {
    let run = run_water_balance(&vec![thirsty_day(6.0); 365], &half_drawn(100.0, true));
    assert_eq!(run.stress_days, 0);
    assert_eq!(run.deficit_mm, 0.0);
    assert_eq!(run.deficit_fraction, 0.0);
    assert_eq!(run.irrigation_mm, 0.0);
    assert_eq!(run.actual_et_mm, run.crop_et_mm);
    assert_eq!(run.rainfall_mm, 6.0 * 365.0);

    let mut then_dry = vec![thirsty_day(6.0); 100];
    then_dry.extend(vec![thirsty_day(0.0); 20]);
    let run = run_water_balance(&then_dry, &half_drawn(100.0, false));
    assert_eq!(run.stress_days, 20 - 9);
}

/// Automatic irrigation refills the root zone on the first day that starts at the readily
/// available water, by exactly the depletion it starts with. At 120 mm available and p = 0.5 the
/// threshold is 60 mm, which ten 6 mm days reach exactly, so the eleventh day applies 60 mm, and
/// it isn't a stress day, since stress begins only past the threshold
#[test]
fn auto_irrigation_tops_up_exactly_the_depletion_at_the_threshold() {
    let run = run_water_balance(&vec![thirsty_day(0.0); 11], &half_drawn(120.0, true));
    assert_eq!(run.irrigation_mm, 60.0);
    assert_eq!(run.stress_days, 0);
    assert_eq!(run.deficit_mm, 0.0);
}

/// The run's totals are its days' sums, added in day order as the TypeScript adds them. Rain
/// above each day's demand keeps the crop unstressed, so actual ET is the crop's own
#[test]
fn the_totals_are_the_sums_of_the_days() {
    let days: Vec<BalanceDay> = (0..40_u32)
        .map(|day| BalanceDay {
            et0_mm: 2.0 + 0.1 * f64::from(day),
            rainfall_mm: if day % 2 == 0 { 8.0 } else { 7.5 },
            irrigation_mm: 0.25 * f64::from(day % 4),
            kcb: KC_MAX,
            canopy_cover_fraction: 0.4,
        })
        .collect();
    let run = run_water_balance(&days, &half_drawn(80.0, false));
    let sum = |term: fn(&BalanceDay) -> f64| days.iter().fold(0.0, |total, day| total + term(day));
    // a basal coefficient at KC_MAX leaves no soil evaporation, so a day's demand is Kcb times ET0
    let crop_et_mm = sum(|day| day.kcb * day.et0_mm);
    assert_eq!(run.crop_et_mm, crop_et_mm);
    assert_eq!(run.actual_et_mm, crop_et_mm);
    assert_eq!(run.rainfall_mm, sum(|day| day.rainfall_mm));
    assert_eq!(run.irrigation_mm, sum(|day| day.irrigation_mm));
    assert_eq!(run.stress_days, 0);
    assert_eq!(run.deficit_mm, 0.0);
}

// The crop coefficient

#[test]
fn a_hundred_day_season_splits_twenty_thirty_thirty_twenty() {
    let calendar = stage_calendar_for(1.0, 100.0);
    assert_eq!(
        calendar,
        StageCalendar {
            planting_day: 1.0,
            initial_days: 20.0,
            development_days: 30.0,
            mid_season_days: 30.0,
            late_season_days: 20.0,
        }
    );
    // a span that doesn't divide evenly keeps its total too, the last stage taking the rest
    let odd = stage_calendar_for(1.0, 37.0);
    assert_eq!(
        [
            odd.initial_days,
            odd.development_days,
            odd.mid_season_days,
            odd.late_season_days
        ],
        [7.0, 11.0, 11.0, 8.0]
    );
    assert_eq!(
        *stage_split_claim().value(),
        StageSplit {
            initial: 0.2,
            development: 0.3,
            mid_season: 0.3,
            late_season: 0.2,
        }
    );
}

/// A season planted on day 1, so a zero-based day is also the count of days since planting
#[test]
fn stages_change_at_the_calendar_boundaries() {
    let calendar = stage_calendar_for(1.0, 100.0);
    let stage = |day: f64| dual_kc_at(day, &calendar, 0.8, 0.5).stage;
    for (day, expected) in [
        (0.0, GrowthStage::Initial),
        (19.0, GrowthStage::Initial),
        (20.0, GrowthStage::Development),
        (49.0, GrowthStage::Development),
        (50.0, GrowthStage::MidSeason),
        (79.0, GrowthStage::MidSeason),
        (80.0, GrowthStage::LateSeason),
        (99.0, GrowthStage::LateSeason),
        (100.0, GrowthStage::Fallow),
        (364.0, GrowthStage::Fallow),
    ] {
        assert_eq!(stage(day), expected, "day {day}");
    }

    // planted on day 300 the season runs on past the new year: day 0 is 66 days in, day 33 is 99
    let winter = stage_calendar_for(300.0, 100.0);
    let stage = |day: f64| dual_kc_at(day, &winter, 0.8, 0.5).stage;
    assert_eq!(stage(298.0), GrowthStage::Fallow);
    assert_eq!(stage(299.0), GrowthStage::Initial);
    assert_eq!(stage(0.0), GrowthStage::MidSeason);
    assert_eq!(stage(33.0), GrowthStage::LateSeason);
    assert_eq!(stage(34.0), GrowthStage::Fallow);
}

#[test]
fn fallow_has_no_cover_and_no_basal_coefficient() {
    assert_eq!(
        dual_kc_at(200.0, &stage_calendar_for(1.0, 100.0), 0.8, 0.5),
        DualKc {
            stage: GrowthStage::Fallow,
            basal: 0.0,
            canopy_cover_fraction: 0.0,
        }
    );
}

/// Mid-season holds the peak cover, and the basal coefficient is equation 98's cover term on it,
/// written as the TypeScript writes it, with the height held to 5 cm at least
#[test]
fn mid_season_basal_is_the_cover_term_of_equation_98() {
    let calendar = stage_calendar_for(1.0, 100.0);
    for (cover, height_m) in [(0.8, 0.5), (0.35, 1.2), (0.99, 0.0)] {
        let kc = dual_kc_at(60.0, &calendar, cover, height_m);
        assert_eq!(kc.stage, GrowthStage::MidSeason);
        assert_eq!(kc.canopy_cover_fraction, cover);
        assert_eq!(
            kc.basal,
            KC_MIN + (KC_MAX - KC_MIN) * cover.powf(1.0 / (1.0 + height_m.max(0.05)))
        );
    }
}

/// Cover starts development at the initial cover, is halfway to the peak halfway through, and
/// falls to the senescent share across the late season
#[test]
fn cover_ramps_through_development_and_the_late_season() {
    let calendar = stage_calendar_for(1.0, 100.0);
    let cover = |day: f64| dual_kc_at(day, &calendar, 0.8, 0.5).canopy_cover_fraction;
    assert_eq!(cover(10.0), INITIAL_CANOPY_COVER);
    assert_eq!(cover(20.0), INITIAL_CANOPY_COVER);
    assert_eq!(
        cover(35.0),
        INITIAL_CANOPY_COVER + (0.8 - INITIAL_CANOPY_COVER) * (15.0 / 30.0)
    );
    assert_eq!(
        cover(90.0),
        0.8 * (1.0 - (1.0 - SENESCENT_COVER_SHARE) * (10.0 / 20.0))
    );
}

/// FAO-56 equation 97's cover term, 1 - exp(-0.7 LAI) at its own coefficient, held under 0.99
#[test]
fn canopy_cover_from_leaf_area_is_the_cover_term_of_equation_97() {
    assert_eq!(
        canopy_cover_from_lai(3.0, 0.7),
        1.0 - (-0.7_f64 * 3.0).exp()
    );
    assert_eq!(canopy_cover_from_lai(0.0, 0.7), 0.0);
    assert_eq!(canopy_cover_from_lai(40.0, 0.7), 0.99);
}

// Soil and the site's water limitation

/// Loam's row reads 130 to 190 mm of available water per meter, so the 0.5 m reference root zone
/// holds 65 to 95 mm, with the row's 9 mm readily evaporable water
#[test]
fn loam_at_half_a_meter_holds_65_to_95_mm() {
    let capacity = soil_water_capacity(SoilTexture::Loam, 0.5);
    assert_eq!(capacity.texture, SoilTexture::Loam);
    assert_eq!(capacity.root_depth_m, 0.5);
    assert_eq!(capacity.total_available_water_mm, interval(65.0, 95.0));
    assert_eq!(capacity.readily_evaporable_mm, 9.0);
    // 1.3 times the mean available water over the 0.1 m surface layer
    assert_eq!(
        capacity.total_evaporable_mm,
        EVAPORABLE_OVER_AVAILABLE * 160.0 * SURFACE_EVAPORATION_DEPTH_M
    );
    assert_eq!(
        soil_water_capacity(SoilTexture::Loam, 0.01).root_depth_m,
        0.05
    );
    assert_eq!(effective_root_depth_m(0.5, 0.3), 0.3);
    assert_eq!(effective_root_depth_m(0.5, 0.02), 0.1);
}

/// A year of steady reference ET, summed as `reference_et` sums it
fn steady_reference_et(daily_mm: f64) -> ReferenceEt {
    let daily = vec![daily_mm; 365];
    ReferenceEt {
        method: Et0Method::Fao56PenmanMonteith,
        fallback_reason: None,
        annual_mm: daily.iter().fold(0.0, |total, value| total + value),
        daily_mm: daily,
        monthly_mean_mm_per_day: [daily_mm; 12],
    }
}

/// Loam deep enough for the 0.5 m reference root zone
fn loam_site(et0: ReferenceEt, monthly_precip_mm: [f64; 12]) -> WaterLimitationInput {
    WaterLimitationInput {
        et0,
        monthly_precip_mm: monthly_precip_mm.to_vec(),
        texture: SoilTexture::Loam,
        soil_depth_m: 1.0,
    }
}

/// With no rain the reference crop lives on the store it starts the year with, at most the root
/// zone's available water and the surface layer's evaporable water. So the index sits just under
/// 1: the balance starts at field capacity, and the year's first days draw on that store
#[test]
fn a_rainless_year_is_limited_with_an_index_near_one() {
    let limitation = water_limitation_of(&loam_site(steady_reference_et(5.0), [0.0; 12]));
    let capacity = soil_water_capacity(SoilTexture::Loam, 0.5);
    let store = capacity.total_available_water_mm.upper + capacity.total_evaporable_mm;
    assert!(limitation.limited);
    assert!(limitation.index < 1.0, "{}", limitation.index);
    assert!(
        limitation.index >= 1.0 - store / (5.0 * 365.0),
        "{}",
        limitation.index
    );
    assert_eq!(limitation.rainfall_mm, 0.0);
    assert_eq!(limitation.aridity_index, 0.0);
}

/// Ten millimeters of rain a day against a demand of about five covers every day, so nothing goes
/// unmet
#[test]
fn rain_above_demand_every_day_is_not_limited() {
    let ten_a_day = [
        310.0, 280.0, 310.0, 300.0, 310.0, 300.0, 310.0, 310.0, 300.0, 310.0, 300.0, 310.0,
    ];
    let limitation = water_limitation_of(&loam_site(steady_reference_et(5.0), ten_a_day));
    assert_eq!(limitation.index, 0.0);
    assert_eq!(limitation.band.interval, interval(0.0, 0.0));
    assert!(!limitation.limited);
    assert_eq!(limitation.rainfall_mm, 3650.0);
    assert_eq!(limitation.reference_et_mm, 1825.0);
    assert_eq!(limitation.aridity_index, 2.0);
}

/// A wet winter and a dry summer, where the soil's store carries winter rain into summer. The
/// index is the reference crop's deficit at the middle of loam's 65 to 95 mm, the band's lower end
/// the deficit at 95 mm and its upper end the deficit at 65 mm, each the TypeScript's own run
#[test]
fn the_band_runs_from_the_high_capacity_deficit_to_the_low() {
    let monthly = [
        120.0, 100.0, 80.0, 40.0, 10.0, 0.0, 0.0, 0.0, 20.0, 60.0, 100.0, 120.0,
    ];
    let et0 = steady_reference_et(3.0);
    let limitation = water_limitation_of(&loam_site(et0.clone(), monthly));

    let capacity = soil_water_capacity(SoilTexture::Loam, 0.5);
    let rainfall = daily_rainfall_from_normals(&monthly);
    let days: Vec<BalanceDay> = et0
        .daily_mm
        .iter()
        .zip(&rainfall)
        .map(|(&et0_mm, &rainfall_mm)| BalanceDay {
            et0_mm,
            rainfall_mm,
            irrigation_mm: 0.0,
            kcb: 1.0,
            canopy_cover_fraction: 1.0,
        })
        .collect();
    let deficit = |total_available_water_mm: f64| {
        run_water_balance(
            &days,
            &BalanceOptions {
                total_available_water_mm,
                depletion_fraction: SITE_REFERENCE_DEPLETION_FRACTION,
                total_evaporable_mm: capacity.total_evaporable_mm,
                readily_evaporable_mm: capacity.readily_evaporable_mm,
                auto_irrigate: false,
            },
        )
        .deficit_fraction
    };

    assert_eq!(limitation.index, deficit(80.0));
    assert_eq!(limitation.band.interval.lower, deficit(95.0));
    assert_eq!(limitation.band.interval.upper, deficit(65.0));
    assert!(limitation.band.interval.lower < limitation.band.interval.upper);
    assert_eq!(limitation.band.confidence, 0.8);
    assert_eq!(limitation.band.interval_kind, IntervalKind::Range);
    assert_eq!(
        limitation.band.dominant_source,
        UncertaintySource::SoilWater
    );
    let contribution = &limitation.band.contributions[0];
    assert_eq!(
        contribution.half_width_fraction,
        (deficit(65.0) - deficit(95.0)).abs() / 2.0
    );
    assert_eq!(
        contribution.note,
        "Available water for a loam spans 65 to 95 mm in the reference root zone"
    );
}

/// No bonus at or below the threshold, all of it where rain covers none of the season's demand,
/// and a straight line between
#[test]
fn shade_benefit_scale_ramps_from_the_threshold_to_one() {
    for index in [0.0, 0.2, WATER_LIMITED_INDEX] {
        assert_eq!(shade_benefit_scale(index), 0.0, "{index}");
    }
    assert_eq!(shade_benefit_scale(1.0), 1.0);
    for index in [0.5, 0.675, 0.9] {
        assert_eq!(
            shade_benefit_scale(index),
            (index - WATER_LIMITED_INDEX) / (1.0 - WATER_LIMITED_INDEX)
        );
    }
    assert!((shade_benefit_scale(0.675) - 0.5).abs() < 1e-12);
}

fn limitation_with(index: f64, rainfall_mm: f64, reference_et_mm: f64) -> WaterLimitation {
    WaterLimitation {
        index,
        band: banded(
            interval(index, index),
            0.8,
            IntervalKind::Range,
            UncertaintySource::SoilWater,
            Vec::new(),
        ),
        aridity_index: rainfall_mm / reference_et_mm,
        reference_et_mm,
        rainfall_mm,
        method: Et0Method::Fao56PenmanMonteith,
        fallback_reason: None,
        limited: index >= WATER_LIMITED_INDEX,
    }
}

#[test]
fn the_shade_benefit_reasons_read_as_the_typescript_writes_them() {
    let temperate = shade_benefit_status_of(&limitation_with(0.2, 800.0, 1000.0));
    assert!(!temperate.active);
    assert_eq!(temperate.scale, 0.0);
    assert_eq!(
        temperate.reason,
        "Rain leaves 20% of the season's water demand unmet, at or below the 35% threshold where the shade benefit starts. The 2 to 3 times gains Barron-Gafford et al. 2019 measured in Arizona come from relieved water stress and don't transfer to a garden this well watered, so panel shade earns no yield bonus here"
    );
    let arid = shade_benefit_status_of(&limitation_with(0.8, 200.0, 1000.0));
    assert!(arid.active);
    assert_eq!(arid.scale, shade_benefit_scale(0.8));
    assert_eq!(
        arid.reason,
        "Rain leaves 80% of the season's water demand unmet, above the 35% threshold where the shade benefit starts"
    );
    assert_eq!(
        et0_method_label(Et0Method::Fao56PenmanMonteith),
        "FAO-56 Penman-Monteith"
    );
    assert_eq!(
        et0_method_label(Et0Method::HargreavesSamani),
        "Hargreaves-Samani"
    );
}

/// JavaScript rounds a tie away from zero, so 12.5% prints as 13% and 652.5 mm as 653 mm, where
/// Rust's own `{:.0}` would print 652 and 1824
#[test]
fn the_description_rounds_ties_as_javascript_does() {
    let mut limitation = limitation_with(0.125, 652.5, 1824.5);
    limitation.band = banded(
        interval(0.05, 0.2),
        0.8,
        IntervalKind::Range,
        UncertaintySource::SoilWater,
        Vec::new(),
    );
    let description = describe_water_limitation(&limitation, "range");
    assert_eq!(description.verdict, "Not limited");
    assert_eq!(
        description.note,
        "Rain leaves 13% of the season's water demand unmet (range: 5% to 20%). 653 mm of rain against 1825 mm of demand."
    );
    assert_eq!(
        describe_water_limitation(&limitation_with(0.5, 300.0, 1000.0), "range").verdict,
        "Limited"
    );
}

// The daily weather an hourly year reduces to

/// A year at 10 °C with no sun, humidity, wind or pressure, from Open-Meteo on UTC, for a test to
/// mark the hours it cares about
fn flat_series() -> HourlySeries {
    HourlySeries {
        utc_millis: (0..HOURS).map(|hour| hour as f64 * 3_600_000.0).collect(),
        ghi_w_m2: vec![0.0; HOURS],
        dry_bulb_c: vec![10.0; HOURS],
        dew_point_c: vec![0.0; HOURS],
        wind_speed_m_s: vec![0.0; HOURS],
        pressure_mb: vec![0.0; HOURS],
        source: "open-meteo".to_owned(),
        offset_minutes: vec![0; HOURS],
    }
}

/// The clock hours of one day's cycle, coldest at 02:00 and warmest at 14:00
const DIURNAL_C: [f32; 24] = [
    5.0, 4.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 14.0, 13.0,
    12.0, 11.0, 10.0, 9.0, 8.0, 7.0, 6.0,
];

/// Each day follows the cycle a tenth of a degree warmer than the day before, under nine hours of
/// 500 W/m2 sun from 08:00, so its extremes are its 02:00 and 14:00 readings and its radiation is
/// nine hours of 1.8 MJ/m2 added up
#[test]
fn a_diurnal_year_reduces_to_its_daily_extremes_and_radiation() {
    let mut series = flat_series();
    let base = |day: usize| day as f32 * 0.1 - 5.0;
    for hour in 0..HOURS {
        let (day, clock) = (hour / 24, hour % 24);
        series.dry_bulb_c[hour] = base(day) + DIURNAL_C[clock];
        series.ghi_w_m2[hour] = if (8..17).contains(&clock) { 500.0 } else { 0.0 };
    }
    let days = daily_weather_from_tmy(&series, 40.0, Some(250.0));
    let sunny_day = (0..9).fold(0.0, |total, _| total + 500.0 * 3600.0 / 1e6);
    assert_eq!(days.len(), 365);
    for (day, weather) in days.iter().enumerate() {
        let t_max_c = f64::from(base(day) + 15.0);
        let t_min_c = f64::from(base(day) + 3.0);
        assert_eq!(weather.day_index as usize, day);
        assert_eq!(weather.t_max_c, t_max_c, "day {day}");
        assert_eq!(weather.t_min_c, t_min_c, "day {day}");
        assert_eq!(weather.t_mean_c, (t_max_c + t_min_c) / 2.0);
        assert_eq!(weather.solar_radiation_mj_m2_day, sunny_day);
        let extraterrestrial = extraterrestrial_radiation_mj_m2_day(40.0, day as f64);
        assert_eq!(weather.extraterrestrial_mj_m2_day, extraterrestrial);
        assert_eq!(
            weather.clear_sky_radiation_mj_m2_day,
            clear_sky_radiation_mj_m2_day(extraterrestrial, 250.0)
        );
        // no pressure in the series, so the elevation's
        assert_eq!(weather.pressure_kpa, atmospheric_pressure_kpa(250.0));
        // and no humidity or wind, which is the fallback method's day
        assert_eq!(weather.actual_vapor_pressure_kpa, None);
        assert_eq!(weather.wind_speed_2m_m_s, None);
    }
}

/// A series with humidity, wind and pressure carries each day's mean dewpoint as its vapor
/// pressure, its mean 10 m wind brought to 2 m, and its mean pressure in kilopascals
#[test]
fn a_humid_series_carries_its_vapor_pressure_wind_and_pressure() {
    let mut series = flat_series();
    series.dew_point_c = vec![8.0; HOURS];
    series.wind_speed_m_s = vec![3.0; HOURS];
    series.pressure_mb = vec![1000.0; HOURS];
    let days = daily_weather_from_tmy(&series, 40.0, None);
    for weather in &days {
        // FAO-56 Annex 2 Table 2.3, the row "8.0 | 1.073"
        let vapor = weather.actual_vapor_pressure_kpa.expect("humid");
        assert_printed(vapor, 1.073, 3);
        assert_eq!(vapor, saturation_vapor_pressure_kpa(8.0));
        assert_eq!(
            weather.wind_speed_2m_m_s,
            Some(wind_speed_at_2m(3.0, TMY_WIND_HEIGHT_M))
        );
        assert_eq!(weather.pressure_kpa, 100.0);
    }
}

/// A warm hour at 23:00 UTC on day 100 and a cold one at 00:00 UTC on day 200 stay on those days
/// on a UTC clock. An hour east the warm hour is already past local midnight, on day 101, and an
/// hour west the cold hour is still the evening of day 199. The year wraps, so an hour west the
/// year's first hour belongs to its last day, and the offset is read hour by hour
#[test]
fn the_local_day_moves_with_the_clock_offset() {
    let warm_hour = 100 * 24 + 23;
    let cold_hour = 200 * 24;
    let mut series = flat_series();
    series.dry_bulb_c[warm_hour] = 30.0;
    series.dry_bulb_c[cold_hour] = -5.0;
    series.dry_bulb_c[0] = 40.0;

    let utc = daily_weather_from_tmy(&series, 40.0, None);
    assert_eq!(utc[100].t_max_c, 30.0);
    assert_eq!(utc[101].t_max_c, 10.0);
    assert_eq!(utc[200].t_min_c, -5.0);
    assert_eq!(utc[0].t_max_c, 40.0);

    series.offset_minutes = vec![60; HOURS];
    let east = daily_weather_from_tmy(&series, 40.0, None);
    assert_eq!(east[100].t_max_c, 10.0);
    assert_eq!(east[101].t_max_c, 30.0);
    assert_eq!(east[200].t_min_c, -5.0);
    assert_eq!(east[0].t_max_c, 40.0);

    series.offset_minutes = vec![-60; HOURS];
    let west = daily_weather_from_tmy(&series, 40.0, None);
    assert_eq!(west[100].t_max_c, 30.0);
    assert_eq!(west[199].t_min_c, -5.0);
    assert_eq!(west[200].t_min_c, 10.0);
    assert_eq!(west[364].t_max_c, 40.0);
    assert_eq!(west[0].t_max_c, 10.0);

    // clocks going forward an hour at the warm hour itself
    series.offset_minutes = (0..HOURS)
        .map(|hour| if hour < warm_hour { 0 } else { 60 })
        .collect();
    let spring = daily_weather_from_tmy(&series, 40.0, None);
    assert_eq!(spring[100].t_max_c, 10.0);
    assert_eq!(spring[101].t_max_c, 30.0);
}

/// A series shorter than a year leaves the days no hour reached at 0 °C with no sun, on the
/// sea-level pressure of Table 2.1's row "0 | 101.3" where there's no elevation either
#[test]
fn days_no_hour_reached_read_zero() {
    let mut series = flat_series();
    for column in [
        &mut series.ghi_w_m2,
        &mut series.dry_bulb_c,
        &mut series.dew_point_c,
        &mut series.wind_speed_m_s,
        &mut series.pressure_mb,
    ] {
        column.truncate(48);
    }
    series.utc_millis.truncate(48);
    series.offset_minutes.truncate(48);
    let days = daily_weather_from_tmy(&series, 40.0, None);
    assert_eq!(days.len(), 365);
    assert_eq!(days[1].t_max_c, 10.0);
    assert_eq!(days[2].t_max_c, 0.0);
    assert_eq!(days[2].t_min_c, 0.0);
    assert_eq!(days[2].solar_radiation_mj_m2_day, 0.0);
    assert_eq!(days[2].pressure_kpa, 101.3);
}

#[test]
fn a_series_without_humidity_or_wind_falls_back_to_hargreaves_samani() {
    let mut series = flat_series();
    assert_eq!(
        et0_method_for(&series),
        Et0MethodChoice {
            method: Et0Method::HargreavesSamani,
            reason: Some(
                "open-meteo supplies no humidity, so reference ET falls back to Hargreaves-Samani"
                    .to_owned()
            ),
        }
    );
    series.dew_point_c[10] = 4.0;
    assert_eq!(
        et0_method_for(&series).reason.as_deref(),
        Some("open-meteo supplies no wind speed, so reference ET falls back to Hargreaves-Samani")
    );
    series.wind_speed_m_s[10] = 2.0;
    assert_eq!(
        et0_method_for(&series),
        Et0MethodChoice {
            method: Et0Method::Fao56PenmanMonteith,
            reason: None,
        }
    );
}

/// Each day's ET is added into its month and the year in day order, and a month's shortwave factor
/// scales the Hargreaves-Samani figure through its radiation term. A month past the end of the
/// factors reads a factor of 0, as the TypeScript's `at` does
#[test]
fn reference_et_sums_each_day_into_its_month_and_the_year() {
    let series = flat_series();
    let mut warm = series.clone();
    for hour in 0..HOURS {
        warm.dry_bulb_c[hour] = 12.0 + DIURNAL_C[hour % 24];
    }
    let days = daily_weather_from_tmy(&warm, 40.0, None);
    let open = reference_et(&days, Et0Method::HargreavesSamani, Some("a reason"), None);
    assert_eq!(open.fallback_reason.as_deref(), Some("a reason"));
    assert_eq!(open.daily_mm.len(), 365);
    for (weather, &value) in days.iter().zip(&open.daily_mm) {
        assert_eq!(value, hargreaves_samani_et0_mm(weather, 1.0));
    }
    assert_eq!(
        open.annual_mm,
        open.daily_mm.iter().fold(0.0, |total, value| total + value)
    );
    let january = open.daily_mm[..31]
        .iter()
        .fold(0.0, |total, value| total + value);
    assert_eq!(open.monthly_mean_mm_per_day[0], january / 31.0);
    let december = open.daily_mm[334..]
        .iter()
        .fold(0.0, |total, value| total + value);
    assert_eq!(open.monthly_mean_mm_per_day[11], december / 31.0);

    let halved = reference_et(&days, Et0Method::HargreavesSamani, None, Some(&[0.5; 12]));
    assert_eq!(halved.daily_mm[200], open.daily_mm[200] * 0.5);
    let short = reference_et(&days, Et0Method::HargreavesSamani, None, Some(&[1.0; 6]));
    assert_eq!(short.daily_mm[100], open.daily_mm[100]);
    assert_eq!(short.daily_mm[200], 0.0);
}

// The shapes the browser reads

#[test]
fn the_shapes_serialize_with_the_typescript_keys() {
    let et0 = steady_reference_et(5.0);
    let value = serde_json::to_value(&et0).expect("serializes");
    assert_keys(
        &value,
        &[
            "method",
            "fallbackReason",
            "dailyMm",
            "monthlyMeanMmPerDay",
            "annualMm",
        ],
    );
    assert_eq!(value["method"], "fao56-penman-monteith");
    assert_eq!(value["fallbackReason"], Value::Null);
    assert_eq!(
        value["monthlyMeanMmPerDay"].as_array().map(Vec::len),
        Some(12)
    );

    let limitation = water_limitation_of(&loam_site(et0, [50.0; 12]));
    let value = serde_json::to_value(&limitation).expect("serializes");
    assert_keys(
        &value,
        &[
            "index",
            "band",
            "aridityIndex",
            "referenceEtMm",
            "rainfallMm",
            "method",
            "fallbackReason",
            "limited",
        ],
    );
    assert_eq!(value["fallbackReason"], Value::Null);
    assert_keys(
        &value["band"],
        &[
            "interval",
            "confidence",
            "intervalKind",
            "dominantSource",
            "contributions",
        ],
    );
    assert_eq!(value["band"]["intervalKind"], "range");
    assert_eq!(value["band"]["dominantSource"], "soil-water");
    assert_eq!(value["band"]["contributions"][0]["source"], "soil-water");

    let value = serde_json::to_value(soil_water_capacity(SoilTexture::SiltyClayLoam, 0.5))
        .expect("serializes");
    assert_keys(
        &value,
        &[
            "texture",
            "rootDepthM",
            "totalAvailableWaterMm",
            "readilyEvaporableMm",
            "totalEvaporableMm",
        ],
    );
    assert_eq!(value["texture"], "silty-clay-loam");
    assert_eq!(
        value["totalAvailableWaterMm"],
        json!({ "lower": 65.0, "upper": 95.0 })
    );

    let value = serde_json::to_value(dual_kc_at(60.0, &stage_calendar_for(1.0, 100.0), 0.8, 0.5))
        .expect("serializes");
    assert_keys(&value, &["stage", "basal", "canopyCoverFraction"]);
    assert_eq!(value["stage"], "mid-season");

    let fallback = ReferenceEt {
        method: Et0Method::HargreavesSamani,
        fallback_reason: Some("why".to_owned()),
        ..steady_reference_et(5.0)
    };
    let value = serde_json::to_value(&fallback).expect("serializes");
    assert_eq!(value["method"], "hargreaves-samani");
    assert_eq!(value["fallbackReason"], "why");
}

/// The two inputs the TypeScript sends, written as it writes them, `null` humidity and all
#[test]
fn the_inputs_read_the_typescript_keys() {
    let day: DailyWeather = serde_json::from_value(json!({
        "dayIndex": 186,
        "tMaxC": 21.5,
        "tMinC": 12.3,
        "tMeanC": 16.9,
        "actualVaporPressureKpa": null,
        "windSpeed2mMS": null,
        "solarRadiationMjM2Day": 22.07,
        "extraterrestrialMjM2Day": 41.09,
        "clearSkyRadiationMjM2Day": 30.9,
        "pressureKpa": 100.1,
    }))
    .expect("reads a TypeScript DailyWeather");
    assert_eq!(day.day_index, 186);
    assert_eq!(day.actual_vapor_pressure_kpa, None);
    assert_eq!(day.wind_speed_2m_m_s, None);

    let series: HourlySeries = serde_json::from_value(json!({
        "utcMillis": [1_704_067_200_000.0, 1_704_070_800_000.0],
        "ghiWM2": [0.0, 12.5],
        "dryBulbC": [4.25, 3.5],
        "dewPointC": [1.0, 0.75],
        "windSpeedMS": [2.5, 3.0],
        "pressureMb": [1013.0, 1012.5],
        "source": "nsrdb-psm3",
        "offsetMinutes": [-300, -300],
    }))
    .expect("reads an hourly series");
    assert_eq!(series.dry_bulb_c, [4.25_f32, 3.5]);
    assert_eq!(series.offset_minutes, [-300, -300]);
    assert_eq!(series.source, "nsrdb-psm3");

    let input: WaterLimitationInput = serde_json::from_value(json!({
        "et0": serde_json::to_value(steady_reference_et(4.0)).expect("serializes"),
        "monthlyPrecipMm": vec![40.0; 12],
        "texture": "sandy-loam",
        "soilDepthM": 0.4,
    }))
    .expect("reads a water limitation input");
    assert_eq!(input.texture, SoilTexture::SandyLoam);
}

#[test]
fn the_enums_write_the_typescript_strings() {
    assert_writes(Et0Method::Fao56PenmanMonteith, "fao56-penman-monteith");
    assert_writes(Et0Method::HargreavesSamani, "hargreaves-samani");
    for (stage, name) in [
        (GrowthStage::Fallow, "fallow"),
        (GrowthStage::Initial, "initial"),
        (GrowthStage::Development, "development"),
        (GrowthStage::MidSeason, "mid-season"),
        (GrowthStage::LateSeason, "late-season"),
    ] {
        assert_writes(stage, name);
    }
    for (texture, name) in TEXTURES {
        assert_writes(texture, name);
        assert_eq!(texture.as_str(), name);
    }
    assert_writes(DripSide::North, "north");
}

/// Three of the module's figures are this app's own, so each claim says so with no tier and no
/// citation, the shape the sources step lists as a gap
#[test]
fn the_unsourced_claims_carry_their_figures_and_no_citation() {
    let textures = texture_water_claim();
    assert!(matches!(textures, Cited::Unsourced { .. }));
    let value = serde_json::to_value(&textures).expect("serializes");
    assert_eq!(value["provenance"], "unsourced");
    assert_eq!(value["tier"], Value::Null);
    assert_eq!(value["citations"], json!([]));
    let names: Vec<&str> = TEXTURES.iter().map(|(_, name)| *name).collect();
    assert_keys(&value["value"], &names);
    assert_eq!(
        value["value"]["loam"],
        json!({ "availableWaterMmPerMeter": [130.0, 190.0], "readilyEvaporableMm": 9.0 })
    );
    for (texture, _) in TEXTURES {
        let low = textures
            .value()
            .profile(texture)
            .available_water_mm_per_meter[0];
        assert_eq!(
            soil_water_capacity(texture, 1.0)
                .total_available_water_mm
                .lower,
            low
        );
    }

    let split = serde_json::to_value(stage_split_claim()).expect("serializes");
    assert_eq!(split["provenance"], "unsourced");
    assert_keys(
        &split["value"],
        &["initial", "development", "midSeason", "lateSeason"],
    );

    let capture = runoff_capture_claim();
    assert_eq!(
        *capture.value(),
        RunoffCapture {
            plain_bed: 0.5,
            basin: 0.8,
        }
    );
    let capture = serde_json::to_value(&capture).expect("serializes");
    assert_eq!(capture["caveat"], Value::Null);
    assert_keys(&capture["value"], &["plainBed", "basin"]);
}

// Rain and shade around the balance

#[test]
fn a_basin_keeps_more_of_the_drip_strip_than_a_plain_bed() {
    let rain = BedRain {
        bed_id: "bed-a".to_owned(),
        sheltered_fraction: 0.4,
        drip_multiple: 1.5,
        crossings: vec![DripCrossing {
            array_id: "array-1".to_owned(),
            row_index: 0,
            row_count: 2,
            side: DripSide::South,
            strip_width_m: 0.3,
            across_row: false,
        }],
    };
    let plain = panel_rain_split(&rain, false);
    assert_eq!(plain.intercepted_fraction, 0.4);
    assert_eq!(plain.reaching_bed_fraction, 1.0 - 0.4);
    assert_eq!(plain.drip_multiple, 1.5 * 0.5);
    assert_eq!(plain.crossings, rain.crossings);
    assert_eq!(panel_rain_split(&rain, true).drip_multiple, 1.5 * 0.8);
}

/// The relative spread of the soil's two ends about their midpoint, the midpoint held to 1 mm at
/// least, in a band whose ends come in either order
#[test]
fn a_millimeter_band_spans_its_two_ends() {
    let band = millimeter_band(30.0, 10.0, "two soils");
    assert_eq!(band.interval, interval(10.0, 30.0));
    assert_eq!(band.contributions[0].half_width_fraction, 0.5);
    assert_eq!(band.contributions[0].note, "two soils");
    assert_eq!(band.dominant_source, UncertaintySource::SoilWater);
    assert_eq!(
        millimeter_band(0.2, 0.6, "").contributions[0].half_width_fraction,
        (0.6_f64 - 0.2).abs() / 2.0
    );
}

#[test]
fn shade_lets_through_the_rest_of_the_shortwave() {
    let factors = shade_shortwave_factors(&[0.3, 1.5, -0.2]);
    assert_eq!(factors.len(), 12);
    assert_eq!(factors[0], 1.0 - 0.3);
    assert_eq!(factors[1], 0.0);
    assert_eq!(factors[2], 1.0);
    // a month past the end of the shade ratios is unshaded
    assert_eq!(factors[11], 1.0);
}

/// The note prints the two coefficients of variation the way a JavaScript template does
#[test]
fn the_tracker_note_prints_the_measured_spread() {
    let note = tracker_rain_note();
    assert!(note.starts_with("A tracker is taken to lie flat in rain"));
    assert!(note.contains("a coefficient of variation of 2.13 under a flat panel in one event, and 0.22 in another where they rotated the panels out of the rain"));
}
