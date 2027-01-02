//! The place a garden stands, from `src/types/site.ts`: its climate, chill, frost, hardiness, soil
//! and water

use serde::{Deserialize, Serialize};

use super::geo::LatLon;
use super::weather::ClimateNormals;
use crate::water::WaterLimitation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChillMetric {
    ChillingHours,
    UtahChillUnits,
    DynamicChillPortions,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChillAccumulation {
    pub chilling_hours: f64,
    pub utah_chill_units: f64,
    pub dynamic_chill_portions: f64,
    pub season_start: f64,
    pub season_end: f64,
}

/// The exceedance level a frost date is read at, written as the bare number of the TypeScript's
/// `10 | 20 | 30 | 40 | 50`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "u8", try_from = "u8")]
pub enum ExceedancePercentile {
    P10,
    P20,
    P30,
    P40,
    P50,
}

impl From<ExceedancePercentile> for u8 {
    fn from(percentile: ExceedancePercentile) -> Self {
        match percentile {
            ExceedancePercentile::P10 => 10,
            ExceedancePercentile::P20 => 20,
            ExceedancePercentile::P30 => 30,
            ExceedancePercentile::P40 => 40,
            ExceedancePercentile::P50 => 50,
        }
    }
}

impl TryFrom<u8> for ExceedancePercentile {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            10 => Ok(Self::P10),
            20 => Ok(Self::P20),
            30 => Ok(Self::P30),
            40 => Ok(Self::P40),
            50 => Ok(Self::P50),
            _ => Err(format!(
                "{value} isn't an exceedance percentile, which is 10, 20, 30, 40 or 50"
            )),
        }
    }
}

/// One value per exceedance percentile, the TypeScript's `Record<ExceedancePercentile, T>`, whose
/// keys JSON writes as the strings `"10"` to `"50"`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ByPercentile<T> {
    #[serde(rename = "10")]
    pub p10: T,
    #[serde(rename = "20")]
    pub p20: T,
    #[serde(rename = "30")]
    pub p30: T,
    #[serde(rename = "40")]
    pub p40: T,
    #[serde(rename = "50")]
    pub p50: T,
}

impl<T> ByPercentile<T> {
    /// The value at `percentile`, as `record[percentile]` reads it in the TypeScript
    pub fn at(&self, percentile: ExceedancePercentile) -> &T {
        match percentile {
            ExceedancePercentile::P10 => &self.p10,
            ExceedancePercentile::P20 => &self.p20,
            ExceedancePercentile::P30 => &self.p30,
            ExceedancePercentile::P40 => &self.p40,
            ExceedancePercentile::P50 => &self.p50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrostExceedanceCurve {
    pub threshold_c: f64,
    pub last_spring_freeze: ByPercentile<f64>,
    pub first_fall_freeze: ByPercentile<f64>,
    pub frost_free_days: ByPercentile<f64>,
    /// True where too few years crossed the threshold for the percentile to name a frost. The two
    /// freeze days then hold the record's sentinel days, the frost-free days are the whole year,
    /// and nothing downstream may print the pair
    pub frost_free: ByPercentile<bool>,
    /// Years of the record with a day at or below the threshold
    pub frost_years: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonGdd {
    #[serde(rename = "base4C")]
    pub base_4c: f64,
    #[serde(rename = "base10C")]
    pub base_10c: f64,
}

/// Where a temperature scheme's extreme minimum came from. Same statistic, different provenance,
/// and the label on screen says which
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HardinessBasis {
    /// The bundled PRISM grid
    Grid,
    /// Thirty years of daily minima, computed here where the grid has no coverage
    WeatherRecord,
}

/// The seven climate variables the Canadian index combines (Ouellet and Sherk 1967, reinterpolated
/// by McKenney et al.). None of them is the USDA statistic
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HardinessIndexVariable {
    ColdestMonthMeanDailyMinTemp,
    #[serde(rename = "frost-free-days-above-0c")]
    FrostFreeDaysAbove0c,
    JuneToNovemberRainfall,
    WarmestMonthMeanDailyMaxTemp,
    JanuaryRainfallWinterHarshness,
    MaxSnowDepth,
    MaxWindGust,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardinessIndexTerm {
    pub variable: HardinessIndexVariable,
    pub value: f64,
}

/// A hardiness zone, tagged by `scheme`. The two temperature schemes are the TypeScript's
/// `TemperatureHardinessRating`: the zone label is a band of mean annual extreme minimum
/// temperature, so the label and the temperature are two spellings of one measurement, and
/// `extreme_min_temp_c` is the band's lower edge, the only temperature a label defines
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "scheme",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum HardinessRating {
    #[serde(rename = "usda-2023")]
    Usda2023 {
        extreme_min_temp_c: f64,
        zone_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        basis: Option<HardinessBasis>,
    },
    Rhs {
        extreme_min_temp_c: f64,
        zone_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        basis: Option<HardinessBasis>,
    },
    /// The TypeScript's `CompositeHardinessRating`. NRCan's zone is a score on a composite index,
    /// so no temperature is recoverable from it and there's no field to hold one (Decision
    /// Record 9)
    Nrcan {
        zone_label: String,
        /// Empty where the published layer carries the zone label alone, which is what NRCan ships
        index_terms: Vec<HardinessIndexTerm>,
    },
}

impl HardinessRating {
    /// `isTemperatureHardiness`: true for the schemes whose zone is a temperature band
    pub fn is_temperature_hardiness(&self) -> bool {
        !matches!(self, Self::Nrcan { .. })
    }
}

/// The eleven texture classes of `src/types/site.ts`, spelled the same
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoilTexture {
    Sand,
    LoamySand,
    SandyLoam,
    Loam,
    SiltLoam,
    Silt,
    ClayLoam,
    SiltyClayLoam,
    SandyClay,
    SiltyClay,
    Clay,
}

impl SoilTexture {
    /// The name the water limitation's note prints, the same string serde writes
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sand => "sand",
            Self::LoamySand => "loamy-sand",
            Self::SandyLoam => "sandy-loam",
            Self::Loam => "loam",
            Self::SiltLoam => "silt-loam",
            Self::Silt => "silt",
            Self::ClayLoam => "clay-loam",
            Self::SiltyClayLoam => "silty-clay-loam",
            Self::SandyClay => "sandy-clay",
            Self::SiltyClay => "silty-clay",
            Self::Clay => "clay",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoilDrainage {
    VeryPoor,
    Poor,
    Moderate,
    Well,
    Excessive,
}

/// Where a soil reading came from
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoilSource {
    Soilgrids,
    Ssurgo,
    User,
    /// The loam this app assumes where no map answered and nobody typed a value
    Default,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilProfile {
    pub ph_units: f64,
    pub texture_class: SoilTexture,
    pub drainage: SoilDrainage,
    pub effective_depth_m: f64,
    pub organic_matter_fraction: f64,
    pub source_id: SoilSource,
    /// Kilometers to the reading where the point itself had none, absent where the reading is the
    /// point's own
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampled_km: Option<f64>,
    /// Present, and only ever true, on the assumed loam that stands in because a SoilGrids request
    /// got no answer. The place step then says the map was out of reach, a different fact from a
    /// map holding no reading nearby
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreachable: Option<bool>,
}

impl SoilProfile {
    /// `isMapSoil`: a reading off a soil map, as against a typed value or the assumed loam
    pub fn is_map_soil(&self) -> bool {
        matches!(self.source_id, SoilSource::Soilgrids | SoilSource::Ssurgo)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimezoneBasis {
    /// The weather service named the zone
    Upstream,
    /// Read off the nearest time-zone city on record
    NearestZone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub id: String,
    pub label: String,
    pub location: LatLon,
    /// `None` when the elevation lookup returned nothing, so 0 m is always a measurement
    pub elevation_m: Option<f64>,
    pub timezone: String,
    pub timezone_basis: TimezoneBasis,
    pub utc_offset_hours: f64,
    pub koppen_code: String,
    /// The TDWG level 3 botanical country the site stands in, `None` off the region grid. It
    /// answers one question, whether a species is native here, and `None` is never read as
    /// nothing being native
    pub botanical_area: Option<String>,
    pub hardiness: Vec<HardinessRating>,
    #[serde(rename = "heatDaysAbove30C")]
    /// A count in a measured year, and a thirty-year mean, so a fraction, in a resolved site's
    /// normals
    pub heat_days_above_30c: f64,
    pub normals: ClimateNormals,
    pub chill: ChillAccumulation,
    pub frost: Vec<FrostExceedanceCurve>,
    /// One season at each frost risk, counted between that level's own two frost dates
    pub season_gdd: ByPercentile<SeasonGdd>,
    pub soil: SoilProfile,
    /// Graded, from a FAO-56 soil-water balance. Its `limited` field is the boolean
    pub water_limitation: WaterLimitation,
}
