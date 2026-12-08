//! Soil water capacity by texture, from a curated reading of FAO-56 Table 19

use serde::{Deserialize, Serialize};

use super::{SoilTexture, SoilWaterCapacity};
use crate::band::interval;
use crate::cited::{unsourced_claim, Cited};

/// One texture's row: available water per meter of root zone as a low and a high end, and the
/// readily evaporable water of the surface layer
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureWaterProfile {
    pub available_water_mm_per_meter: [f64; 2],
    pub readily_evaporable_mm: f64,
}

/// The table keyed by texture. The TypeScript holds it as a `Record<SoilTexture, ...>`, so it
/// serializes as one object with the textures in the TypeScript's order, and `profile` reads it
/// with a match the compiler checks covers every texture
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TextureWater {
    pub sand: TextureWaterProfile,
    pub loamy_sand: TextureWaterProfile,
    pub sandy_loam: TextureWaterProfile,
    pub loam: TextureWaterProfile,
    pub silt_loam: TextureWaterProfile,
    pub silt: TextureWaterProfile,
    pub clay_loam: TextureWaterProfile,
    pub silty_clay_loam: TextureWaterProfile,
    pub sandy_clay: TextureWaterProfile,
    pub silty_clay: TextureWaterProfile,
    pub clay: TextureWaterProfile,
}

impl TextureWater {
    pub fn profile(&self, texture: SoilTexture) -> TextureWaterProfile {
        match texture {
            SoilTexture::Sand => self.sand,
            SoilTexture::LoamySand => self.loamy_sand,
            SoilTexture::SandyLoam => self.sandy_loam,
            SoilTexture::Loam => self.loam,
            SoilTexture::SiltLoam => self.silt_loam,
            SoilTexture::Silt => self.silt,
            SoilTexture::ClayLoam => self.clay_loam,
            SoilTexture::SiltyClayLoam => self.silty_clay_loam,
            SoilTexture::SandyClay => self.sandy_clay,
            SoilTexture::SiltyClay => self.silty_clay,
            SoilTexture::Clay => self.clay,
        }
    }
}

const fn row(low: f64, high: f64, readily_evaporable_mm: f64) -> TextureWaterProfile {
    TextureWaterProfile {
        available_water_mm_per_meter: [low, high],
        readily_evaporable_mm,
    }
}

/// Each texture's available water per meter and readily evaporable water, curated from FAO-56
/// Table 19's ranges and declared unsourced by `texture_water_claim`
pub const TEXTURE_WATER: TextureWater = TextureWater {
    sand: row(55.0, 105.0, 4.0),
    loamy_sand: row(70.0, 120.0, 6.0),
    sandy_loam: row(110.0, 190.0, 8.0),
    loam: row(130.0, 190.0, 9.0),
    silt_loam: row(130.0, 210.0, 10.0),
    silt: row(150.0, 230.0, 10.0),
    clay_loam: row(130.0, 200.0, 10.0),
    silty_clay_loam: row(130.0, 190.0, 11.0),
    sandy_clay: row(120.0, 180.0, 9.0),
    silty_clay: row(130.0, 170.0, 11.0),
    clay: row(120.0, 200.0, 12.0),
};

/// FAO-56 tabulates these by texture class but the endpoints were NOT checked against the primary
/// text, so they ship uncited, since a real source beside them would read as verification
pub fn texture_water_claim() -> Cited<TextureWater> {
    unsourced_claim(
        TEXTURE_WATER,
        "The available water and readily evaporable water for each soil texture are a curated approximation of the FAO-56 Table 19 ranges. The table itself wasn't verified against the primary document, so no citation is attached",
        Some("The width of every irrigation band on this panel comes from this range. Read the whole band as the answer, and take no midpoint from it"),
    )
}

/// FAO-56 evaporates from a 0.10 to 0.15 m surface layer, Ze of equation 73. The shallow end is
/// taken
pub const SURFACE_EVAPORATION_DEPTH_M: f64 = 0.1;

/// Total evaporable water as a multiple of available water, since FAO-56's form, equation 73,
/// needs a wilting point the site record doesn't store
pub const EVAPORABLE_OVER_AVAILABLE: f64 = 1.3;

/// Total available water over the root depth (FAO-56 equation 82) as the texture's range, and the
/// surface layer's evaporable water, held at least 1 mm above the readily evaporable water because
/// equation 74 divides by their difference. A root zone under 5 cm reads as 5 cm
pub fn soil_water_capacity(texture: SoilTexture, root_depth_m: f64) -> SoilWaterCapacity {
    let profile = TEXTURE_WATER.profile(texture);
    let depth = root_depth_m.max(0.05);
    let [low, high] = profile.available_water_mm_per_meter;
    let mean = (low + high) / 2.0;
    let total_evaporable_mm = (EVAPORABLE_OVER_AVAILABLE * mean * SURFACE_EVAPORATION_DEPTH_M)
        .max(profile.readily_evaporable_mm + 1.0);
    SoilWaterCapacity {
        texture,
        root_depth_m: depth,
        total_available_water_mm: interval(low * depth, high * depth),
        readily_evaporable_mm: profile.readily_evaporable_mm,
        total_evaporable_mm,
    }
}

/// FAO-56 rooting depths are for deep, well-managed soils. A shallow bed truncates them, and no
/// root zone reads shallower than 10 cm
pub fn effective_root_depth_m(potential_m: f64, soil_depth_m: f64) -> f64 {
    potential_m.min(soil_depth_m).max(0.1)
}
