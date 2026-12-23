//! The PV chain's settings and what it returns, from `src/types/energy.ts`.
//!
//! The physics keeps its own structs in `agv_sim::pv`, with the same numbers and without the
//! words: the loss labels, the array's id, the reference definition and the provenance stay here,
//! because the energy panel prints them and `agv-sim` carries only figures

use serde::{Deserialize, Serialize};

use crate::band::Banded;
use crate::cited::Cited;

/// Faiman is the default and the Sandia/King form stays available, because the energy ratio
/// measures its own model-form spread from the AC each year of the chain works out both ways
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CellTemperatureModel {
    Faiman,
    Sapm,
}

/// Faiman 2008's two heat-loss coefficients, the constant one and the one that scales with wind
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaimanCoefficients {
    pub u0: f64,
    pub u1: f64,
}

/// King et al. 2004's module-temperature coefficients, and `delta_t_c`, the cell's rise over the
/// module's back at 1,000 W/m2
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SapmThermalCoefficients {
    pub a: f64,
    pub b: f64,
    pub delta_t_c: f64,
}

/// One line of the PVWatts v5 loss stack (Dobos 2014)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LossComponent {
    Soiling,
    Shading,
    Snow,
    Mismatch,
    Wiring,
    Connections,
    LightInducedDegradation,
    Nameplate,
    Age,
    Availability,
}

/// A loss, its fraction and the words the energy panel prints beside it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemLoss {
    pub component: LossComponent,
    pub fraction: f64,
    pub label: String,
}

/// The PVWatts v5 inverter curve, scaled by the nominal efficiency over the reference one
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InverterModel {
    pub nominal_efficiency: f64,
    pub reference_efficiency: f64,
}

/// Everything one run of the chain reads besides the array and the weather
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PvChainOptions {
    pub cell_temperature_model: CellTemperatureModel,
    pub faiman: FaimanCoefficients,
    pub sapm: SapmThermalCoefficients,
    /// PVWatts v5 temperature coefficient of power, per degree C
    pub gamma_pdc_per_c: f64,
    pub losses: Vec<SystemLoss>,
    pub dc_ac_ratio: f64,
    pub inverter: InverterModel,
    pub bifacial: bool,
    pub row_shading: bool,
    /// Shortwave reflectance of the ground the rows stand on, from the plot's ground cover
    pub ground_albedo: f64,
    /// How much of the ground is under snow, hour by hour, or `None`, written as `null`, where
    /// nothing is known about the site's winters. `None` reads as bare ground all year, because
    /// the alternative would be inventing a snowfield for a garden whose location isn't resolved
    pub snow_cover: Option<Vec<f32>>,
}

/// One array's year, the physics' `ArrayEnergy` with the array's id on it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrayEnergy {
    pub array_id: String,
    pub module_count: u32,
    pub aperture_area_m2: f64,
    pub land_area_m2: f64,
    pub ground_cover_ratio: f64,
    pub nameplate_dc_kw: f64,
    pub nameplate_ac_kw: f64,
    pub dc_ac_ratio: f64,
    pub annual_poa_kwh_per_m2: f64,
    pub bifacial_gain_fraction: f64,
    pub row_shading_loss_fraction: f64,
    pub system_loss_fraction: f64,
    pub annual_dc_kwh: f64,
    pub annual_ac_kwh: f64,
    pub clipping_loss_kwh: f64,
    pub clipping_loss_fraction: f64,
    pub specific_yield_kwh_per_kwp: f64,
    pub performance_ratio: f64,
    /// The same year's AC through the other cell-temperature model, which the energy ratio's
    /// band reads
    pub alternate_ac_kwh: f64,
}

/// The denominator of the land equivalent ratio's electricity term (Decision Record 2.8). The
/// ratio means nothing without it, so it travels with every report as data a caller can read
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceSystem {
    pub ground_cover_ratio: f64,
    pub tilt_deg: f64,
    pub surface_azimuth_deg: f64,
    pub dc_ac_ratio: f64,
    pub definition: String,
    pub annual_ac_kwh_per_m2_land: f64,
}

/// The plot's year of electricity, summed over its arrays, with the energy ratio's band and the
/// provenance of every stage of the chain
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PvEnergyReport {
    pub arrays: Vec<ArrayEnergy>,
    pub nameplate_dc_kw: f64,
    pub nameplate_ac_kw: f64,
    pub dc_ac_ratio: f64,
    pub annual_ac_kwh: f64,
    pub clipping_loss_kwh: f64,
    pub clipping_loss_fraction: f64,
    /// The stack that ran, so the readout can't drift from the model
    pub losses: Vec<SystemLoss>,
    pub system_loss_fraction: f64,
    pub row_shading_loss_fraction: f64,
    pub bifacial_gain_fraction: f64,
    pub specific_yield_kwh_per_kwp: f64,
    pub annual_ac_kwh_per_m2_land: f64,
    pub land_area_m2: f64,
    pub reference: ReferenceSystem,
    pub energy_ratio: Banded,
    pub provenance: Vec<Cited<String>>,
}
