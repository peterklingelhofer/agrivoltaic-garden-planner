//! The climate normals, the two id enums and the hourly year of `src/types/weather.ts`

use serde::{Deserialize, Serialize};

use crate::water::HourlySeries;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WeatherSourceId {
    OpenMeteo,
    PvgisSarah3,
    NsrdbPsm3,
    NasaPower,
    UserUpload,
}

/// `ClosureComponent` of `src/types/weather.ts`: the component the closure rewrites where a year's
/// GHI = DNI cos z + DHI misses (Decision Record 2.5a). `Diffuse` is every source's rule, `Beam`
/// PVGIS's
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClosureComponent {
    #[default]
    Diffuse,
    Beam,
}

impl From<ClosureComponent> for agv_sim::ClosureComponent {
    fn from(component: ClosureComponent) -> Self {
        match component {
            ClosureComponent::Diffuse => Self::Diffuse,
            ClosureComponent::Beam => Self::Beam,
        }
    }
}

impl ClosureComponent {
    fn is_diffuse(&self) -> bool {
        *self == Self::Diffuse
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkySubdivision {
    TregenzaMf1,
    ReinhartMf2,
    ReinhartMf4,
}

/// Each monthly list runs January to December. The TypeScript types them as plain arrays, so
/// they're `Vec` here where a `ByMonth` would be `[f64; 12]`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClimateNormals {
    pub monthly_mean_temp_c: Vec<f64>,
    pub monthly_min_temp_c: Vec<f64>,
    pub monthly_max_temp_c: Vec<f64>,
    pub monthly_precip_mm: Vec<f64>,
    pub monthly_mean_dli_mol_m2_day: Vec<f64>,
    #[serde(rename = "heatDaysAbove30C")]
    /// A count in a measured year, and a thirty-year mean, so a fraction, in a resolved site's
    /// normals
    pub heat_days_above_30c: f64,
    pub normals_period: String,
    /// The upstream whose daily record these were aggregated from
    pub source: WeatherSourceId,
}

/// One hourly year of weather, every column of the planner's `TmySeries` that a model here reads,
/// one entry per hour, where hour 0 is 00:00 UTC on 1 January as the TypeScript takes it.
///
/// `irradiance_offset_ms` is `TmySeries.irradianceOffsetMs`: from the start of an hour's row to the
/// moment its irradiance stands for, which is where its sun is read (`irradiance_instants`).
/// The field has no default: a year written before it existed fails to read, so every year
/// carries the moment its source documents (Decision Record 2.5a).
///
/// `closure_component` is `TmySeries.closureComponent`, left out of the JSON for every source whose
/// closure rewrites the diffuse, which is all but PVGIS's.
///
/// The `f32` columns stay `f32` and widen where they're read, as a `Float32Array` element does,
/// so both sides add the same doubles. JSON has no typed array, so a caller sends each column as a
/// plain array (`Array.from`). `offset_minutes` is the series' clock at each hour in minutes east
/// of UTC, daylight saving included, which the caller works out as `HourlySeries` describes.
/// `precip_mm` is the rain in each hour where the source carries it, and `None`, left out of the
/// JSON, where it doesn't (Decision Record 14.1).
///
/// The water balance keeps its own `HourlySeries` this round, and `From` copies the five columns
/// it reads out of this one. A later cleanup merges the two
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherYear {
    pub source: WeatherSourceId,
    /// The series' fixed offset from UTC, which stands for every hour where it knows no zone
    pub utc_offset_hours: f64,
    pub irradiance_offset_ms: f64,
    #[serde(default, skip_serializing_if = "ClosureComponent::is_diffuse")]
    pub closure_component: ClosureComponent,
    pub utc_millis: Vec<f64>,
    pub ghi_w_m2: Vec<f32>,
    pub dni_w_m2: Vec<f32>,
    pub dhi_w_m2: Vec<f32>,
    pub dry_bulb_c: Vec<f32>,
    pub dew_point_c: Vec<f32>,
    pub wind_speed_m_s: Vec<f32>,
    pub pressure_mb: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precip_mm: Option<Vec<f32>>,
    pub offset_minutes: Vec<i32>,
}

impl WeatherYear {
    /// `irradianceInstants(weather)` in `src/sim/solar.ts`: the moment each hour's irradiance stands
    /// for, the one instant its sun is read at
    pub fn irradiance_instants(&self) -> Vec<f64> {
        agv_sim::irradiance_instants(&self.utc_millis, self.irradiance_offset_ms)
    }
}

impl From<&WeatherYear> for HourlySeries {
    fn from(weather: &WeatherYear) -> Self {
        Self {
            utc_millis: weather.utc_millis.clone(),
            ghi_w_m2: weather.ghi_w_m2.clone(),
            dry_bulb_c: weather.dry_bulb_c.clone(),
            dew_point_c: weather.dew_point_c.clone(),
            wind_speed_m_s: weather.wind_speed_m_s.clone(),
            pressure_mb: weather.pressure_mb.clone(),
            // the id as serde spells it, which is what the TypeScript's `${weather.source}` prints
            // in a fallback reason, so the spelling has one home
            source: match serde_json::to_value(weather.source) {
                Ok(serde_json::Value::String(id)) => id,
                _ => String::new(),
            },
            offset_minutes: weather.offset_minutes.clone(),
        }
    }
}
