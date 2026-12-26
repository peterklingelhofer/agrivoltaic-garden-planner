//! The light a bed gets, over the year and over one crop's season, from `src/types/light.ts`.
//! The raster itself holds `Float32Array`s and never crosses as JSON

use serde::{Deserialize, Serialize};

use super::weather::SkySubdivision;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RasterQuality {
    pub subdivision: SkySubdivision,
    pub sun_direction_count: u32,
    pub substeps_per_hour: u32,
    pub par_fraction: f64,
    pub photon_conversion_umol_per_j: f64,
    pub interreflection_applied: bool,
    pub seasonal_par_half_width_fraction: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightHomogeneity {
    pub coefficient_of_variation: f64,
    pub min_over_mean: f64,
}

/// A bed's mean light on one plane above the ground, with and without the surroundings' share
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedLightAtHeight {
    pub height_m: f64,
    pub monthly_mean_dli_mol_m2_day: [f64; 12],
    pub monthly_baked_mean_dli_mol_m2_day: [f64; 12],
}

/// Each monthly array runs January to December
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedLight {
    pub bed_id: String,
    /// How high the bed's soil stands above the ground, which a crop's own height adds to
    pub raised_height_m: f64,
    pub cell_count: u32,
    pub monthly_mean_dli_mol_m2_day: [f64; 12],
    /// The bake's own under-array mean, the panels and anything drawn. The surroundings' shade
    /// leaves it alone, so the design ceiling can read the array's share on its own
    pub monthly_baked_mean_dli_mol_m2_day: [f64; 12],
    pub monthly_min_dli_mol_m2_day: [f64; 12],
    pub monthly_open_sky_dli_mol_m2_day: [f64; 12],
    pub monthly_rsr: [f64; 12],
    pub annual_mean_dli_mol_m2_day: f64,
    /// How much of the sky the bed sees, averaged over its cells: 1 is open ground, 0 is roofed
    /// over. The geometry that costs a bed diffuse light by day also slows its heat loss to the
    /// sky at night, the mechanism behind every claim that panels hold frost off
    /// (`src/recommend/frost.ts`)
    pub sky_view_factor: f64,
    pub homogeneity: LightHomogeneity,
    /// The mean light on planes above the ground, the lowest first. Every other figure here is read
    /// at the ground. A crop is judged on the light at its own height, which `light_for_crop` reads
    /// between these
    pub at_heights: Vec<BedLightAtHeight>,
    pub quality: RasterQuality,
}

/// Months 1 to 12, both ends included. A window whose start comes after its end wraps past
/// December
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowingWindow {
    pub start_month: u32,
    pub end_month: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonLight {
    pub bed_id: String,
    pub window: GrowingWindow,
    pub mean_dli_mol_m2_day: f64,
    pub min_monthly_dli_mol_m2_day: f64,
    pub max_monthly_dli_mol_m2_day: f64,
    pub cumulative_rsr: f64,
    /// The season's shade from the bake alone, the panels and anything drawn, before the
    /// surroundings answer
    pub baked_rsr: f64,
    pub days_above_disorder_ceiling: u32,
}
