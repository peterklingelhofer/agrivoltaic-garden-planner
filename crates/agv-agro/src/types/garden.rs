//! The garden plot and what's drawn on it, from `src/types/garden.ts`, with the ground cover of
//! `src/types/ground.ts` beside its one user

use serde::{Deserialize, Serialize};

use super::geo::{Polygon2D, Vec2M};
use super::pv::PvArray;
use super::site::SoilProfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IrrigationMethod {
    None,
    Hand,
    Sprinkler,
    Drip,
    SubsurfaceDrip,
    Flood,
}

/// The watering a bed gets. The app sets `available` and the applied depth from the method, and
/// `none` is the one method that means no water to count on
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Irrigation {
    pub method: IrrigationMethod,
    pub available: bool,
    pub applied_mm_per_year: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CanopyTier {
    Overstory,
    MidCanopy,
    Shrub,
    HerbGround,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MicroclimateModifierKind {
    ThermalMass,
    Windbreak,
    WaterBody,
    StoneWall,
    Hedge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicroclimateModifier {
    pub kind: MicroclimateModifierKind,
    pub footprint: Polygon2D,
    pub height_m: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaterHarvestingScale {
    MicroBasin,
    MacroCatchment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterHarvestingElement {
    pub scale: WaterHarvestingScale,
    pub footprint: Polygon2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlantingRole {
    TargetCrop,
    Nurse,
    Insectary,
    Cover,
    Trap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Planting {
    pub id: String,
    pub bed_id: String,
    pub crop_id: String,
    pub cultivar_id: Option<String>,
    pub role: PlantingRole,
    pub tier: CanopyTier,
    pub sow_day: f64,
    pub harvest_start_day: f64,
    pub harvest_end_day: f64,
    pub plant_count: u32,
    /// True where the grower chose the sowing day, absent in a garden saved before the page kept
    /// it. Nothing here reads it: it's carried so a plot writes back as it was read
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sow_typed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bed {
    pub id: String,
    pub label: String,
    pub footprint: Polygon2D,
    pub area_m2: f64,
    pub soil: SoilProfile,
    pub irrigation: Irrigation,
    pub raised_height_m: f64,
    pub modifiers: Vec<MicroclimateModifier>,
    pub water_harvesting: Vec<WaterHarvestingElement>,
    pub plantings: Vec<Planting>,
}

/// Something standing near the space that shades it, inside the boundary or outside it, tagged by
/// `kind`. The light bake shades with its faces the way it shades with a panel (Decision Record 26)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Obstruction {
    /// A house, drawn as a box opaque from the ground to its eaves
    House {
        id: String,
        label: String,
        /// Four corners in plot meters. The walls stand on its edges and the top lies at
        /// `height_m`
        footprint: Polygon2D,
        /// Ground to eaves
        height_m: f64,
    },
    /// A tree, as the box its crown fills, on a trunk the bake ignores. The leafless months are
    /// the ones outside the site's growing window, and an evergreen keeps the in-leaf figure all
    /// year
    Tree {
        id: String,
        label: String,
        /// Four corners in plot meters, the crown seen from above
        footprint: Polygon2D,
        /// Ground to the underside of the crown
        crown_base_m: f64,
        /// Ground to the top of the crown
        height_m: f64,
        evergreen: bool,
        /// The share of light that passes the crown in leaf
        transmittance: f64,
        /// The share that passes the bare crown, unused while `evergreen`
        leafless_transmittance: f64,
    },
}

/// What is lying on the ground under and between the panels. Its albedo enters the
/// ground-reflected irradiance on the modules, a bifacial module's rear side and the light the
/// ground bounces up onto the panels' undersides and down again
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GroundCover {
    BareSoil,
    Grass,
    WoodChip,
    StrawMulch,
    LightGravel,
}

impl GroundCover {
    /// `GROUND_COVERS`, every cover the editor offers, in its order
    pub const ALL: [GroundCover; 5] = [
        Self::BareSoil,
        Self::Grass,
        Self::WoodChip,
        Self::StrawMulch,
        Self::LightGravel,
    ];

    /// `DEFAULT_GROUND_COVER`. Grass carries 0.20, the ground reflectance PVWatts v5 assumes when
    /// nothing better is known, and every figure printed before the cover was a choice was
    /// computed against it, so the default moves nobody's answer
    pub const DEFAULT: GroundCover = Self::Grass;

    /// Old settled snow, the cover the weather lays over whichever one the grower chose for part of
    /// the year, read from the physics rather than copied. Oke 1987 puts fresh snow near 0.80 to
    /// 0.90 and old and melting snow at roughly 0.40 to 0.70. Neither Oke nor Thevenard and Haddad
    /// 2006 states 0.70: it's a point at the top of the old-snow band, chosen so a modeled winter
    /// isn't flattered
    pub const SNOW_ALBEDO: f64 = agv_sim::snow::SNOW_ALBEDO;

    /// `GROUND_COVER_ALBEDO`: the shortwave albedo from mid-morning to mid-afternoon, dry, seen from
    /// above. `src/data/albedo.ts` holds the source of each figure and the words a grower reads
    pub fn albedo(self) -> f64 {
        match self {
            Self::BareSoil => 0.13,
            Self::Grass => 0.2,
            Self::WoodChip => 0.15,
            Self::StrawMulch => 0.35,
            Self::LightGravel => 0.45,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GardenPlot {
    pub id: String,
    pub site_id: String,
    pub label: String,
    pub boundary: Polygon2D,
    pub north_offset_deg: f64,
    pub origin_offset_m: Vec2M,
    pub beds: Vec<Bed>,
    pub arrays: Vec<PvArray>,
    pub obstructions: Vec<Obstruction>,
    pub ground_cover: GroundCover,
}
