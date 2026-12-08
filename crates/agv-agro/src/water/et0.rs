//! FAO-56 reference evapotranspiration (chapters 3 and 4), the daily weather an hourly year
//! reduces to, and how panel shade enters the reference figure

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use super::{at, month_index_of_day, DailyWeather, Et0Method, ReferenceEt, DAYS_PER_YEAR};

const MINUTES_PER_HOUR: i64 = 60;
const MINUTES_PER_DAY: i64 = MINUTES_PER_HOUR * 24;

/// FAO-56 defines the reference surface as a 0.12 m grass with a fixed albedo (equation 38)
pub const REFERENCE_ALBEDO: f64 = 0.23;
/// σ of FAO-56 equation 39
pub const STEFAN_BOLTZMANN_MJ_M2_DAY_K4: f64 = 4.903e-9;
/// Gsc of FAO-56 equation 21
pub const SOLAR_CONSTANT_MJ_M2_MIN: f64 = 0.082;
/// FAO-56 takes K = °C + 273.16 in the longwave term of equation 39
pub const KELVIN_OFFSET: f64 = 273.16;

/// Open-Meteo, PVGIS and NASA POWER report wind at 10 m, so FAO-56's log profile in
/// `wind_speed_at_2m` brings it down to 2 m from here. The NSRDB's wind is MERRA-2 reanalysis at
/// 2 m and is scaled up to this height at ingest, in tmy.ts's `normalizeWeather`, so every source
/// lands on the same convention before it reaches this constant
pub const TMY_WIND_HEIGHT_M: f64 = 10.0;

/// FAO-56 equation 11. `src/sim/vapor.ts` holds the TypeScript's one definition, which the Growing
/// Season Index in `src/sim/phenology.ts` reads too
pub fn saturation_vapor_pressure_kpa(temp_c: f64) -> f64 {
    0.6108 * ((17.27 * temp_c) / (temp_c + 237.3)).exp()
}

/// FAO-56 equation 13, which equation 6 reads at the day's mean temperature
pub fn slope_saturation_vapor_pressure_kpa_per_c(temp_c: f64) -> f64 {
    (4098.0 * saturation_vapor_pressure_kpa(temp_c)) / (temp_c + 237.3).powi(2)
}

/// FAO-56 equation 7, the pressure an elevation implies, for a series that carries none
pub fn atmospheric_pressure_kpa(elevation_m: f64) -> f64 {
    101.3 * ((293.0 - 0.0065 * elevation_m) / 293.0).powf(5.26)
}

/// FAO-56 equation 8, with its latent heat of 2.45 MJ/kg folded into the coefficient
pub fn psychrometric_constant_kpa_per_c(pressure_kpa: f64) -> f64 {
    0.000665 * pressure_kpa
}

/// FAO-56 equation 47, the log wind profile over short grass, from the measurement height down to
/// the 2 m that equation 6 reads
pub fn wind_speed_at_2m(speed_m_s: f64, height_m: f64) -> f64 {
    if height_m == 2.0 {
        speed_m_s
    } else {
        (speed_m_s * 4.87) / (67.8 * height_m - 5.42).ln()
    }
}

/// FAO-56 equation 22, written as the TypeScript writes it
fn to_radians(deg: f64) -> f64 {
    (deg * PI) / 180.0
}

/// FAO-56 equation 24, where the day number J is `day_index + 1`
pub fn solar_declination_rad(day_index: f64) -> f64 {
    0.409 * (((2.0 * PI) / DAYS_PER_YEAR as f64) * (day_index + 1.0) - 1.39).sin()
}

/// FAO-56 equation 25, with the cosine held to [-1, 1] so a polar night reads 0 and a midnight sun
/// reads π
pub fn sunset_hour_angle_rad(latitude_deg: f64, day_index: f64) -> f64 {
    (-to_radians(latitude_deg).tan() * solar_declination_rad(day_index).tan())
        .clamp(-1.0, 1.0)
        .acos()
}

/// FAO-56 equation 21 for a daily period, with the inverse relative Earth-Sun distance of
/// equation 23
pub fn extraterrestrial_radiation_mj_m2_day(latitude_deg: f64, day_index: f64) -> f64 {
    let latitude = to_radians(latitude_deg);
    let declination = solar_declination_rad(day_index);
    let sunset = sunset_hour_angle_rad(latitude_deg, day_index);
    let inverse_distance =
        1.0 + 0.033 * (((2.0 * PI) / DAYS_PER_YEAR as f64) * (day_index + 1.0)).cos();
    ((24.0 * 60.0) / PI)
        * SOLAR_CONSTANT_MJ_M2_MIN
        * inverse_distance
        * (sunset * latitude.sin() * declination.sin()
            + latitude.cos() * declination.cos() * sunset.sin())
}

/// FAO-56 equation 37, for a site with no calibrated Angstrom coefficients
pub fn clear_sky_radiation_mj_m2_day(extraterrestrial_mj_m2_day: f64, elevation_m: f64) -> f64 {
    (0.75 + 2e-5 * elevation_m) * extraterrestrial_mj_m2_day
}

/// FAO-56 equations 38 to 40, net shortwave less net longwave. `shortwave_factor` is the share of
/// open-sky shortwave that still reaches the ground under an array. Net longwave is deliberately
/// left at its open-sky value: the reduced sky view factor does cut nocturnal longwave loss, but no
/// work in the corpus records a quantified figure for it. A day with no humidity reads its vapor
/// pressure at the minimum temperature, equation 48's dewpoint near Tmin
pub fn net_radiation_mj_m2_day(day: &DailyWeather, shortwave_factor: f64) -> f64 {
    let vapor = day
        .actual_vapor_pressure_kpa
        .unwrap_or_else(|| saturation_vapor_pressure_kpa(day.t_min_c));
    let shortwave = (1.0 - REFERENCE_ALBEDO) * day.solar_radiation_mj_m2_day * shortwave_factor;
    let clearness = if day.clear_sky_radiation_mj_m2_day <= 0.0 {
        1.0
    } else {
        (day.solar_radiation_mj_m2_day / day.clear_sky_radiation_mj_m2_day).clamp(0.25, 1.0)
    };
    let longwave = STEFAN_BOLTZMANN_MJ_M2_DAY_K4
        * (((day.t_max_c + KELVIN_OFFSET).powi(4) + (day.t_min_c + KELVIN_OFFSET).powi(4)) / 2.0)
        * (0.34 - 0.14 * vapor.max(0.0).sqrt())
        * (1.35 * clearness - 0.35);
    shortwave - longwave
}

/// FAO-56 equation 6, daily step, with the soil heat flux taken as zero as equation 42 allows for
/// a day
pub fn penman_monteith_et0_mm(day: &DailyWeather, shortwave_factor: f64) -> f64 {
    let vapor_actual = day.actual_vapor_pressure_kpa.unwrap_or(0.0);
    let wind = day.wind_speed_2m_m_s.unwrap_or(0.0);
    let slope = slope_saturation_vapor_pressure_kpa_per_c(day.t_mean_c);
    let psychrometric = psychrometric_constant_kpa_per_c(day.pressure_kpa);
    let vapor_saturation = (saturation_vapor_pressure_kpa(day.t_max_c)
        + saturation_vapor_pressure_kpa(day.t_min_c))
        / 2.0;
    let radiation_term = 0.408 * slope * net_radiation_mj_m2_day(day, shortwave_factor);
    let aerodynamic_term = ((psychrometric * 900.0) / (day.t_mean_c + 273.0))
        * wind
        * (vapor_saturation - vapor_actual).max(0.0);
    ((radiation_term + aerodynamic_term) / (slope + psychrometric * (1.0 + 0.34 * wind))).max(0.0)
}

/// FAO-56 equation 52, the documented fallback where the source ships no humidity or wind, with
/// its radiation term converted to millimeters by equation 20's 0.408. It's driven entirely by
/// extraterrestrial radiation and the diurnal temperature range, so panel shade enters it the same
/// way, through the radiation term
pub fn hargreaves_samani_et0_mm(day: &DailyWeather, shortwave_factor: f64) -> f64 {
    (0.0023
        * (day.t_mean_c + 17.8)
        * (day.t_max_c - day.t_min_c).max(0.0).sqrt()
        * 0.408
        * day.extraterrestrial_mj_m2_day
        * shortwave_factor)
        .max(0.0)
}

pub fn et0_for_day(day: &DailyWeather, method: Et0Method, shortwave_factor: f64) -> f64 {
    match method {
        Et0Method::HargreavesSamani => hargreaves_samani_et0_mm(day, shortwave_factor),
        Et0Method::Fao56PenmanMonteith => penman_monteith_et0_mm(day, shortwave_factor),
    }
}

/// The part of the TypeScript's `TmySeries` the daily reduction reads, one entry per hour, where
/// hour 0 is 00:00 UTC on 1 January as the TypeScript takes it.
///
/// The `f32` columns stay `f32` and widen where they're read, as a `Float32Array` element does, so
/// both sides add the same doubles. `offset_minutes` is the series' clock at each hour in minutes
/// east of UTC, daylight saving included. The TypeScript asks `seriesOffsetMinutesAt`, which needs
/// the platform's time-zone database, so the caller works it out and this reads it. A series on a
/// fixed offset has every entry equal, and an hour past the end of the column reads 0, which is
/// UTC. `utc_millis` travels for the caller, and nothing here reads it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HourlySeries {
    pub utc_millis: Vec<f64>,
    pub ghi_w_m2: Vec<f32>,
    pub dry_bulb_c: Vec<f32>,
    pub dew_point_c: Vec<f32>,
    pub wind_speed_m_s: Vec<f32>,
    pub pressure_mb: Vec<f32>,
    /// The weather source's id, which a fallback reason names
    pub source: String,
    pub offset_minutes: Vec<i32>,
}

/// The method a series supports and, for the fallback, the reason, which the TypeScript returns
/// as `{ method, reason }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Et0MethodChoice {
    pub method: Et0Method,
    pub reason: Option<String>,
}

/// Penman-Monteith where the series carries both humidity and wind, Hargreaves-Samani with its
/// reason otherwise. A column of zeros is one the source never filled
pub fn et0_method_for(weather: &HourlySeries) -> Et0MethodChoice {
    let any_non_zero = |values: &[f32]| values.iter().any(|&value| value != 0.0);
    let humid = any_non_zero(&weather.dew_point_c);
    if humid && any_non_zero(&weather.wind_speed_m_s) {
        Et0MethodChoice {
            method: Et0Method::Fao56PenmanMonteith,
            reason: None,
        }
    } else {
        Et0MethodChoice {
            method: Et0Method::HargreavesSamani,
            reason: Some(format!(
                "{} supplies no {}, so reference ET falls back to Hargreaves-Samani",
                weather.source,
                if humid { "wind speed" } else { "humidity" }
            )),
        }
    }
}

/// The year's hours reduced to 365 days of FAO-56 inputs. Each hour lands on its day on the
/// site's clock, so a night's minimum falls within one day, and the year wraps, so an hour before
/// the first local midnight belongs to the last day. FAO-56 defines both the clear-sky term and
/// the psychrometric pressure at sea level, so sea level is the stated fallback where the elevation
/// lookup returned nothing, and the series' measured pressure is preferred over either whenever it
/// carries one. A day no hour reached reads 0 for both temperatures
pub fn daily_weather_from_tmy(
    weather: &HourlySeries,
    latitude_deg: f64,
    elevation_m: Option<f64>,
) -> Vec<DailyWeather> {
    let elevation = elevation_m.unwrap_or(0.0);
    let mut maxima = [f64::NEG_INFINITY; DAYS_PER_YEAR];
    let mut minima = [f64::INFINITY; DAYS_PER_YEAR];
    let mut radiation = [0.0; DAYS_PER_YEAR];
    let mut dew_point = [0.0; DAYS_PER_YEAR];
    let mut wind = [0.0; DAYS_PER_YEAR];
    let mut pressure = [0.0; DAYS_PER_YEAR];
    let mut counts = [0.0_f64; DAYS_PER_YEAR];

    for hour in 0..weather.dry_bulb_c.len() {
        // the TypeScript's floor-then-wrap on the same whole minutes, in integers
        let offset = weather.offset_minutes.get(hour).copied().unwrap_or(0);
        let local_minutes = hour as i64 * MINUTES_PER_HOUR + i64::from(offset);
        let day = local_minutes
            .div_euclid(MINUTES_PER_DAY)
            .rem_euclid(DAYS_PER_YEAR as i64) as usize;
        let temperature = at(&weather.dry_bulb_c, hour);
        maxima[day] = maxima[day].max(temperature);
        minima[day] = minima[day].min(temperature);
        radiation[day] += at(&weather.ghi_w_m2, hour) * 3600.0 / 1e6;
        dew_point[day] += at(&weather.dew_point_c, hour);
        wind[day] += at(&weather.wind_speed_m_s, hour);
        pressure[day] += at(&weather.pressure_mb, hour);
        counts[day] += 1.0;
    }

    let humid = et0_method_for(weather).method == Et0Method::Fao56PenmanMonteith;
    (0..DAYS_PER_YEAR)
        .map(|day| {
            let samples = counts[day].max(1.0);
            let t_max_c = if maxima[day].is_finite() {
                maxima[day]
            } else {
                0.0
            };
            let t_min_c = if minima[day].is_finite() {
                minima[day]
            } else {
                0.0
            };
            let mean_pressure_mb = pressure[day] / samples;
            let extraterrestrial_mj_m2_day =
                extraterrestrial_radiation_mj_m2_day(latitude_deg, day as f64);
            DailyWeather {
                day_index: day as u32,
                t_max_c,
                t_min_c,
                t_mean_c: (t_max_c + t_min_c) / 2.0,
                actual_vapor_pressure_kpa: humid
                    .then(|| saturation_vapor_pressure_kpa(dew_point[day] / samples)),
                wind_speed_2m_m_s: humid
                    .then(|| wind_speed_at_2m(wind[day] / samples, TMY_WIND_HEIGHT_M)),
                solar_radiation_mj_m2_day: radiation[day],
                extraterrestrial_mj_m2_day,
                clear_sky_radiation_mj_m2_day: clear_sky_radiation_mj_m2_day(
                    extraterrestrial_mj_m2_day,
                    elevation,
                ),
                pressure_kpa: if mean_pressure_mb > 0.0 {
                    mean_pressure_mb / 10.0
                } else {
                    atmospheric_pressure_kpa(elevation)
                },
            }
        })
        .collect()
}

/// Annual reference ET. `shortwave_factor_by_month` carries the share of open-sky shortwave still
/// reaching the ground in each month, which is how panel shade enters the water balance, and a
/// month past the end of it reads a factor of 0, as the TypeScript's `at` does
pub fn reference_et(
    days: &[DailyWeather],
    method: Et0Method,
    fallback_reason: Option<&str>,
    shortwave_factor_by_month: Option<&[f64]>,
) -> ReferenceEt {
    let mut daily_mm = Vec::with_capacity(days.len());
    let mut month_totals = [0.0; 12];
    let mut month_days = [0.0; 12];
    let mut annual_mm = 0.0;
    for day in days {
        let month = month_index_of_day(f64::from(day.day_index));
        let factor = shortwave_factor_by_month.map_or(1.0, |factors| at(factors, month));
        let value = et0_for_day(day, method, factor);
        daily_mm.push(value);
        month_totals[month] += value;
        month_days[month] += 1.0;
        annual_mm += value;
    }
    ReferenceEt {
        method,
        fallback_reason: fallback_reason.map(str::to_owned),
        daily_mm,
        monthly_mean_mm_per_day: std::array::from_fn(|month| {
            if month_days[month] == 0.0 {
                0.0
            } else {
                month_totals[month] / month_days[month]
            }
        }),
        annual_mm,
    }
}

pub const SHADE_ET_NOTE: &str = "Reference ET under the array is recomputed with the sunlight (net shortwave) cut by the simulated relative shade ratio. That lowers both transpiration and soil evaporation. Vapor pressure deficit and wind are left unchanged. Studies under panels report which way they move but no usable size, and the direction differs between dry and temperate climates";

pub const SHADE_ET_MEASURED_ANCHOR: &str = "Measured figures for how much water shade saves: actual evapotranspiration down 10 to 30 percent at 50 to 70 percent transmitted light (Marrou et al. 2013), and lettuce water consumption down about 20 percent (Elamri et al. 2018). The proportionality to intercepted radiation is an inference";

/// Marrou et al. 2013 measured 10 to 30 percent less actual evapotranspiration about a 20 percent
/// center, so the modeled saving carries a relative half width of half its own size
pub const SHADE_ET_RELATIVE_HALF_WIDTH: f64 = 0.5;

/// The share of open-sky shortwave reaching the ground in each month under the bed's monthly
/// relative shade ratio, the factors `reference_et` takes. A month past the end of `monthly_rsr`
/// reads as unshaded
pub fn shade_shortwave_factors(monthly_rsr: &[f64]) -> Vec<f64> {
    (0..12)
        .map(|month| (1.0 - at(monthly_rsr, month)).clamp(0.0, 1.0))
        .collect()
}
