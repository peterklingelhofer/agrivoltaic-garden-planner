//! The site as it was in one measured year, from the year half of `src/data/site.ts`.
//!
//! A `Site` is a place's climate summarized into the figures the rules read: frost dates,
//! degree-days, chill, heat days, monthly normals and a water index. Every one is computed from
//! weather, so a year's weather gives a year's site, and everything that takes a `Site` runs on
//! the year unchanged. That's the mechanism behind a season (Decision Record 14): a
//! recommendation is this science on the typical year, and a season is the same science on the
//! year that happened (Decision Record 14.1)

use agv_sim::units::{mol_per_m2_from_wh_per_m2, PAR_FRACTION_DEFAULT};

use super::agronomy::{
    chill_accumulation, daily_temperature, frost_exceedance_curve, heat_days_above, season_gdd,
    DailyTemperature, FROST_THRESHOLDS_C,
};
use super::{at, math_max, DAYS, HOURS_PER_DAY};
use crate::clock::month_of_day;
use crate::types::{ClimateNormals, ExceedancePercentile, LatLon, Site, SoilProfile, WeatherYear};
use crate::water::{
    daily_weather_from_tmy, et0_method_for, reference_et, water_limitation_of, HourlySeries,
    WaterLimitation, WaterLimitationInput,
};

/// The percentile a site's season is read at where no grower's setting applies. At 20 percent,
/// about one year in five has a later last spring frost than the curve names, and about one in five
/// an earlier first fall frost
pub const DEFAULT_FROST_PERCENTILE: ExceedancePercentile = ExceedancePercentile::P20;

/// The site water-limitation index, from a FAO-56 daily balance over the year. An index can
/// express the gradient between Barron-Gafford's Arizona site and a temperate garden, which the
/// boolean gate of Decision Record 6 can't. That boolean is `WaterLimitation::limited`. The year's
/// hours give both the days and the reference method they support. The rain is the normals'
/// monthly figure, so a measured year's own rain arrives through `normals_of_year`
pub fn site_water_limitation(
    location: &LatLon,
    elevation_m: Option<f64>,
    soil: &SoilProfile,
    normals: &ClimateNormals,
    weather: &WeatherYear,
) -> WaterLimitation {
    let series = HourlySeries::from(weather);
    let choice = et0_method_for(&series);
    let days = daily_weather_from_tmy(&series, location.latitude_deg, elevation_m);
    water_limitation_of(&WaterLimitationInput {
        et0: reference_et(&days, choice.method, choice.reason.as_deref(), None),
        monthly_precip_mm: normals.monthly_precip_mm.clone(),
        texture: soil.texture_class,
        soil_depth_m: soil.effective_depth_m,
    })
}

/// The zero-based month a zero-based day index falls in, `monthOfDay(day) - 1`
fn month_index(day: usize) -> usize {
    month_of_day(day as f64) as usize - 1
}

/// The climate normals a single year would have written, from its own hours.
///
/// The thirty-year normals are what a place is like, and these are what it was like that year,
/// so everything downstream that reads a monthly mean (the season origin, the snow cover in the
/// PV chain, the crop calendar's brightest month) sees that year. A month's temperatures are the
/// means of its days' stored means, minima and maxima. Its daily light integral is its summed GHI
/// over its days, as photons at `PAR_FRACTION_DEFAULT`, each hour binned to the month of its day
/// and an hour past the 365th day to December.
/// Rain is the year's own only where the source carried it (Decision Record 14.1), summed over
/// the hours the GHI column has. Otherwise the base normals stand, because an absent column says
/// nothing about the rain, and a zero would claim a dry year. The period is the year as text
pub fn normals_of_year(
    base: &ClimateNormals,
    weather: &WeatherYear,
    daily: &DailyTemperature,
    year: u32,
    heat_days_above_30c: f64,
) -> ClimateNormals {
    let mut mean_sum = [0.0; 12];
    let mut min_sum = [0.0; 12];
    let mut max_sum = [0.0; 12];
    let mut days = [0.0; 12];
    for day in 0..DAYS {
        let month = month_index(day);
        mean_sum[month] += at(&daily.mean_c, day);
        min_sum[month] += at(&daily.min_c, day);
        max_sum[month] += at(&daily.max_c, day);
        days[month] += 1.0;
    }
    let mut ghi_wh = [0.0; 12];
    let mut rain_mm = [0.0; 12];
    for hour in 0..weather.ghi_w_m2.len() {
        let month = month_index((hour / HOURS_PER_DAY).min(DAYS - 1));
        ghi_wh[month] += at(&weather.ghi_w_m2, hour);
        if let Some(precip) = &weather.precip_mm {
            rain_mm[month] += at(precip, hour);
        }
    }
    let per_day = |sums: &[f64; 12]| -> Vec<f64> {
        (0..12)
            .map(|month| sums[month] / math_max(days[month], 1.0))
            .collect()
    };
    ClimateNormals {
        monthly_mean_temp_c: per_day(&mean_sum),
        monthly_min_temp_c: per_day(&min_sum),
        monthly_max_temp_c: per_day(&max_sum),
        monthly_precip_mm: match weather.precip_mm {
            None => base.monthly_precip_mm.clone(),
            Some(_) => rain_mm.to_vec(),
        },
        monthly_mean_dli_mol_m2_day: (0..12)
            .map(|month| {
                mol_per_m2_from_wh_per_m2(
                    ghi_wh[month] / math_max(days[month], 1.0),
                    PAR_FRACTION_DEFAULT,
                )
            })
            .collect(),
        heat_days_above_30c,
        normals_period: year.to_string(),
        source: weather.source,
    }
}

/// The site as it was in one measured year, `weather` with its calendar `year`.
///
/// The frost curves, heat days, normals, chill, season degree-days and water index are
/// recomputed from the year in the TypeScript's field order, and every other field stays the
/// site's: the Koppen class, hardiness, botanical area and soil belong to the place. The frost
/// curve of a single year is its own two dates at every percentile, which is what an exceedance
/// curve degenerates to with one sample, and is exactly what a season wants: the frost there was.
/// The year carries one curve per threshold of `FROST_THRESHOLDS_C`, read rotated south of the
/// equator, and its season's degree-days read the first curve at every percentile
pub fn site_for_year(site: &Site, year: u32, weather: &WeatherYear) -> Site {
    let daily = daily_temperature(weather);
    let southern = site.location.latitude_deg < 0.0;
    let frost = FROST_THRESHOLDS_C.map(|threshold_c| {
        frost_exceedance_curve(std::slice::from_ref(&daily.min_c), threshold_c, southern)
    });
    let heat_days_above_30c = f64::from(heat_days_above(weather, 30.0));
    let normals = normals_of_year(&site.normals, weather, &daily, year, heat_days_above_30c);
    let water_limitation = site_water_limitation(
        &site.location,
        site.elevation_m,
        &site.soil,
        &normals,
        weather,
    );
    Site {
        heat_days_above_30c,
        normals,
        chill: chill_accumulation(weather),
        frost: frost.to_vec(),
        season_gdd: season_gdd(weather, &frost[0]),
        water_limitation,
        ..site.clone()
    }
}
