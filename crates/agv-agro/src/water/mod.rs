//! The water balance, ported from `src/data/water.ts` with the shapes of `src/types/water.ts`:
//! FAO-56 reference evapotranspiration, the daily weather an hourly year reduces to, soil water
//! capacity by texture, the four-stage crop coefficient, the dual coefficient root-zone balance,
//! the site's water limitation and the shade and rain terms around them.
//!
//! FAO-56 is Allen et al. 1998, Irrigation and Drainage Paper 56. Decision Record 6 gates every
//! shade-driven yield gain on a water-limited site, and `water_limitation_of` grades that gate.
//!
//! Each function does the arithmetic of the TypeScript it replaced in that TypeScript's order,
//! which is how the parity sweep that retired it agreed to the last digit wherever both reached
//! the same math library. Three mappings kept that true.
//! `f64::clamp` stands for the `clamp` of `src/data/util.ts`, since both test the low bound first
//! and pass a NaN or a negative zero through. A literal integer power (`** 2`, `** 4`) is `powi`,
//! because JavaScriptCore, the engine under `bun test`, evaluates one by repeated squaring as
//! `powi` does, and a fractional power is `powf`. Degrees become radians through the TypeScript's
//! own `(deg * PI) / 180.0`, since `f64::to_radians` multiplies by a rounded constant that can move
//! the last bit

mod balance;
mod et0;
mod limitation;
mod rain;
mod soil;

pub use balance::{
    canopy_cover_from_lai, daily_rainfall_from_normals, dual_kc_at, millimeter_band,
    run_water_balance, stage_calendar_for, stage_split_claim, BalanceDay, BalanceOptions,
    StageSplit, INITIAL_CANOPY_COVER, KC_MAX, KC_MIN, SENESCENT_COVER_SHARE,
};
pub use et0::{
    atmospheric_pressure_kpa, clear_sky_radiation_mj_m2_day, daily_weather_from_tmy, et0_for_day,
    et0_method_for, extraterrestrial_radiation_mj_m2_day, hargreaves_samani_et0_mm,
    net_radiation_mj_m2_day, penman_monteith_et0_mm, psychrometric_constant_kpa_per_c,
    reference_et, saturation_vapor_pressure_kpa, shade_shortwave_factors,
    slope_saturation_vapor_pressure_kpa_per_c, solar_declination_rad, sunset_hour_angle_rad,
    wind_speed_at_2m, Et0MethodChoice, HourlySeries, KELVIN_OFFSET, REFERENCE_ALBEDO,
    SHADE_ET_MEASURED_ANCHOR, SHADE_ET_NOTE, SHADE_ET_RELATIVE_HALF_WIDTH,
    SOLAR_CONSTANT_MJ_M2_MIN, STEFAN_BOLTZMANN_MJ_M2_DAY_K4, TMY_WIND_HEIGHT_M,
};
pub use limitation::{
    describe_water_limitation, et0_method_label, shade_benefit_scale, shade_benefit_status_of,
    water_limitation_of, WaterLimitationDescription, WaterLimitationInput,
    SITE_REFERENCE_DEPLETION_FRACTION, SITE_REFERENCE_ROOT_DEPTH_M,
    UNQUANTIFIED_MICROCLIMATE_CAVEAT, WATER_LIMITED_INDEX,
};
pub use rain::{
    panel_rain_split, runoff_capture_claim, tracker_rain_note, RunoffCapture,
    RAIN_DISTRIBUTION_CV_FLAT, RAIN_DISTRIBUTION_CV_ROTATED, RAIN_SHADOW_CAVEAT,
};
pub use soil::{
    effective_root_depth_m, soil_water_capacity, texture_water_claim, TextureWater,
    TextureWaterProfile, EVAPORABLE_OVER_AVAILABLE, SURFACE_EVAPORATION_DEPTH_M, TEXTURE_WATER,
};

use serde::{Deserialize, Serialize};

use crate::band::{Banded, Interval};

/// Penman-Monteith is the FAO-56 primary method and needs humidity and wind. Hargreaves-Samani is
/// the documented fallback for a weather source that ships neither, and reads temperature and
/// extraterrestrial radiation only
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Et0Method {
    Fao56PenmanMonteith,
    HargreavesSamani,
}

/// One day of the weather the FAO-56 daily equations read, on the site's own clock
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyWeather {
    /// Zero-based day of a 365-day year, so FAO-56's day number J is this plus one
    pub day_index: u32,
    pub t_max_c: f64,
    pub t_min_c: f64,
    pub t_mean_c: f64,
    /// `None` where the source ships no humidity, which forces the fallback method
    pub actual_vapor_pressure_kpa: Option<f64>,
    pub wind_speed_2m_m_s: Option<f64>,
    pub solar_radiation_mj_m2_day: f64,
    pub extraterrestrial_mj_m2_day: f64,
    pub clear_sky_radiation_mj_m2_day: f64,
    pub pressure_kpa: f64,
}

/// A year of reference evapotranspiration, day by day and summarized
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceEt {
    pub method: Et0Method,
    pub fallback_reason: Option<String>,
    pub daily_mm: Vec<f64>,
    pub monthly_mean_mm_per_day: [f64; 12],
    pub annual_mm: f64,
}

/// FAO-56's four crop stages, and `Fallow` outside the season
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GrowthStage {
    Fallow,
    Initial,
    Development,
    MidSeason,
    LateSeason,
}

/// FAO-56 four-stage growth curve, anchored on the planting calendar
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageCalendar {
    /// One-based day of the year
    pub planting_day: f64,
    pub initial_days: f64,
    pub development_days: f64,
    pub mid_season_days: f64,
    pub late_season_days: f64,
}

/// The basal crop coefficient Kcb on one day, with the canopy cover it was read from
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DualKc {
    pub stage: GrowthStage,
    pub basal: f64,
    pub canopy_cover_fraction: f64,
}

pub use crate::types::SoilTexture;

/// What a root zone of one texture holds: total available water (FAO-56 equation 82) as a range,
/// and the surface layer's readily and total evaporable water (equation 73)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilWaterCapacity {
    pub texture: SoilTexture,
    pub root_depth_m: f64,
    pub total_available_water_mm: Interval,
    pub readily_evaporable_mm: f64,
    pub total_evaporable_mm: f64,
}

/// The side of a bed a drip strip runs along, in the plot frame
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DripSide {
    North,
    South,
    East,
    West,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DripCrossing {
    pub array_id: String,
    pub row_index: u32,
    pub row_count: u32,
    /// The side of the bed the strip runs along, in the plot frame
    pub side: DripSide,
    pub strip_width_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedRain {
    pub bed_id: String,
    /// Share of the bed in the panels' rain shadow, averaged over the site's rain-hour wind rose
    pub sheltered_fraction: f64,
    /// Panel water landing on the bed as a multiple of the bed's own open-ground rain, before any
    /// loss
    pub drip_multiple: f64,
    pub crossings: Vec<DripCrossing>,
}

/// Panels shelter most of a plot from rain and concentrate it into drip lines (Elamri et al.
/// 2018). Both halves are modeled, and both are thin evidence
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelRainSplit {
    pub intercepted_fraction: f64,
    pub reaching_bed_fraction: f64,
    /// The bed's own `BedRain::drip_multiple`, after whatever share the bed's own capture keeps
    pub drip_multiple: f64,
    pub crossings: Vec<DripCrossing>,
}

/// One season of the FAO-56 root-zone balance, summed over its days
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterBalanceRun {
    pub crop_et_mm: f64,
    pub actual_et_mm: f64,
    pub deficit_mm: f64,
    pub deficit_fraction: f64,
    pub rainfall_mm: f64,
    pub irrigation_mm: f64,
    pub stress_days: u32,
}

/// Replaces the boolean gate of Decision Record 6. The index is a graded season deficit fraction,
/// zero on a site whose rainfall covers reference demand and one where none of it is covered
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterLimitation {
    pub index: f64,
    pub band: Banded,
    pub aridity_index: f64,
    pub reference_et_mm: f64,
    pub rainfall_mm: f64,
    pub method: Et0Method,
    pub fallback_reason: Option<String>,
    pub limited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadeBenefitStatus {
    pub active: bool,
    pub scale: f64,
    pub reason: String,
}

/// The clock's year length, in the index type the daily arrays here are sized with
const DAYS_PER_YEAR: usize = crate::clock::DAYS_PER_YEAR as usize;

/// `at` from `src/data/util.ts`: the value at `index`, or 0 past the end, where the TypeScript
/// reads `undefined ?? 0`. An `f32` widens exactly, as a `Float32Array` element does when read
fn at<T: Copy + Into<f64>>(values: &[T], index: usize) -> f64 {
    values.get(index).copied().map_or(0.0, Into::into)
}

/// `monthOfDay(day) - 1` from `src/data/util.ts`: the zero-based month a zero-based day falls in,
/// read off the clock's one month table
fn month_index_of_day(day: f64) -> usize {
    crate::clock::month_of_day(day) as usize - 1
}

/// JavaScript's `value.toFixed(digits)`, for the sentences this crate writes. Both round the
/// double's exact value and differ only on an exact tie, which `toFixed` takes away from zero and
/// Rust's `{:.N}` takes to the even neighbor: 652.5 prints as 653 in JavaScript and as 652 from
/// `{:.0}` alone, and 0.125 to two places as 0.13 against 0.12. A double sits on a tie only when
/// the value times 2 to the `digits` has a fractional part of exactly one half. That product is
/// exact, since it only moves the exponent, and the next double away from zero rounds the tie as
/// JavaScript does. Adding 0.0 turns a negative zero into the `0` JavaScript prints, and a value
/// just below zero keeps its sign, as `(-0.4).toFixed(0)` prints `-0`
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    let scaled = value * 2f64.powi(digits as i32);
    let stepped = if scaled.fract().abs() == 0.5 {
        if value > 0.0 {
            value.next_up()
        } else {
            value.next_down()
        }
    } else {
        value
    };
    format!("{:.digits$}", stepped + 0.0)
}

/// `toFixed(0)`, the whole numbers the water sentences print
fn to_fixed_0(value: f64) -> String {
    to_fixed(value, 0)
}
