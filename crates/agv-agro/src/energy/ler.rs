//! The electricity term of the agrivoltaic land equivalent ratio, from `src/sim/pv/ler.ts`.
//!
//! Dupraz et al. 2011 give the formulation, and Decision Record 2.8 states its denominator: a
//! sole-use fixed-tilt array on the same land with the same hardware, so the ratio isolates the
//! agrivoltaic design decision alone. The band is built from named contributions. The reference
//! definition dominates, the cell-temperature model form is measured by running the chain both
//! ways, and the shading treatment is the one term that doesn't cancel between numerator and
//! denominator

use agv_sim::math::clamp;
use agv_sim::SolarPosition;
use serde::{Deserialize, Serialize};

use super::report::run_annual_chain_for;
use crate::band::{
    banded, interval, widen_band, Banded, IntervalKind, UncertaintyContribution, UncertaintySource,
};
use crate::text::to_fixed;
use crate::types::{
    ArrayEnergy, CellTemperatureModel, PvArray, PvChainOptions, ReferenceSystem, TrackerConfig,
    WeatherYear,
};

/// Sole-use fixed-tilt plants are conventionally built at this ground cover ratio, and the
/// ratio scales inversely with it
pub const REFERENCE_GROUND_COVER_RATIO: f64 = 0.4;
/// The range sole-use plants are built across, which sets the reference's own band
pub const REFERENCE_GCR_BOUNDS: [f64; 2] = [0.35, 0.45];
pub const REFERENCE_DC_AC_RATIO: f64 = 1.2;
pub const REFERENCE_MAX_TILT_DEG: f64 = 35.0;
pub const REFERENCE_MIN_TILT_DEG: f64 = 10.0;

pub const REFERENCE_DEFINITION: &str = "Sole-use reference: a fixed-tilt solar farm with nothing grown under it, on the same land, using the same modules, inverter model and loss stack, at ground cover ratio 0.40, equator-facing, tilted at the site latitude clamped to 10-35 degrees, DC:AC ratio 1.20. Both systems are expressed as annual AC kWh per square meter of land, land area being module aperture divided by ground cover ratio. The land equivalent ratio (LER) follows Dupraz et al. 2011";

/// The site latitude, clamped to 10 to 35 degrees
pub fn reference_tilt_deg(latitude_deg: f64) -> f64 {
    clamp(
        latitude_deg.abs(),
        REFERENCE_MIN_TILT_DEG,
        REFERENCE_MAX_TILT_DEG,
    )
}

/// Equator-facing: south in the northern hemisphere, north in the southern
pub fn reference_azimuth_deg(latitude_deg: f64) -> f64 {
    if latitude_deg >= 0.0 {
        180.0
    } else {
        0.0
    }
}

/// The same hardware in the sole-use layout. Keeping the module identical is deliberate: it makes
/// the ratio isolate the agrivoltaic design decision alone, the comparison Dupraz et al. 2011 make.
/// The derived metrics are the array's own, as the TypeScript's spread leaves them, and the chain
/// never reads them
pub fn reference_array(array: &PvArray, latitude_deg: f64) -> PvArray {
    let mut reference = array.clone();
    reference.tracker = TrackerConfig::Fixed {
        tilt_deg: reference_tilt_deg(latitude_deg),
        surface_azimuth_deg: reference_azimuth_deg(latitude_deg),
    };
    reference.geometry.pitch_m = array.geometry.collector_width_m / REFERENCE_GROUND_COVER_RATIO;
    reference
}

fn gcr_half_width() -> f64 {
    let [low, high] = REFERENCE_GCR_BOUNDS;
    (REFERENCE_GROUND_COVER_RATIO / low - REFERENCE_GROUND_COVER_RATIO / high) / 2.0
}

/// `REFERENCE_DEFINITION_CONTRIBUTION`: the band the reference's own ground cover ratio puts on
/// the ratio, a function because the note formats the constants
pub fn reference_definition_contribution() -> UncertaintyContribution {
    let [low, high] = REFERENCE_GCR_BOUNDS;
    UncertaintyContribution {
        source: UncertaintySource::OpticalGeometry,
        half_width_fraction: gcr_half_width(),
        note: format!(
            "The reference is defined at ground cover ratio {REFERENCE_GROUND_COVER_RATIO}. Sole-use solar plants are built between {low} and {high}, and the electricity part of the ratio scales inversely with that choice"
        ),
    }
}

/// `rowShadingContribution`: the row shading model's error, which the reference and the array
/// suffer by different amounts, so it stays in the ratio. A plot with a dual-axis array adds that
/// the bypass-diode rule moves its year by more than this band
pub fn row_shading_contribution(arrays: &[PvArray]) -> UncertaintyContribution {
    let note = "Row-to-row shading is averaged across the row spacing, with the outer row open on its outward side, and a dual-axis array's panels are counted one by one. The row ahead cuts each face's direct sunlight and hides part of its sky and ground, and a shaded front loses each block of cells behind a bypass diode the shade touches. It leaves out how the modules are wired into strings. The reference and the array shade themselves by different amounts, so this error doesn't cancel out of the ratio";
    let dual_axis = arrays
        .iter()
        .any(|array| matches!(array.tracker, TrackerConfig::DualAxis { .. }));
    UncertaintyContribution {
        source: UncertaintySource::OpticalGeometry,
        half_width_fraction: 0.03,
        note: if dual_axis {
            format!("{note}. For a dual-axis array the bypass-diode rule moves the year by far more than this band, which carries the rows' error only")
        } else {
            note.to_owned()
        },
    }
}

/// Annual AC energy per square meter of land, over every array, and 0 for no land
fn energy_per_land_area(energies: &[ArrayEnergy]) -> f64 {
    let land = energies
        .iter()
        .fold(0.0, |total, entry| total + entry.land_area_m2);
    let ac = energies
        .iter()
        .fold(0.0, |total, entry| total + entry.annual_ac_kwh);
    if land > 0.0 {
        ac / land
    } else {
        0.0
    }
}

/// `NO_ARRAY_ENERGY_RATIO`: the electricity partial of a plot with no panels on it, a zero band
/// with no contributions. A garden with no arrays can still be planted and its combinations
/// scored, with the electricity term saying that there's none
pub fn no_array_energy_ratio() -> Banded {
    banded(
        interval(0.0, 0.0),
        0.8,
        IntervalKind::Range,
        UncertaintySource::OpticalGeometry,
        Vec::new(),
    )
}

/// The agrivoltaic arrays' energy per land area over the reference's, and 0 where the reference
/// makes none
pub fn energy_ratio_midpoint(agrivoltaic: &[ArrayEnergy], reference: &[ArrayEnergy]) -> f64 {
    let denominator = energy_per_land_area(reference);
    if denominator > 0.0 {
        energy_per_land_area(agrivoltaic) / denominator
    } else {
        0.0
    }
}

fn reference_options(options: &PvChainOptions) -> PvChainOptions {
    PvChainOptions {
        dc_ac_ratio: REFERENCE_DC_AC_RATIO,
        ..options.clone()
    }
}

/// The ratio's band, the reference it was taken against and the reference arrays' own years
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyRatioResult {
    pub ratio: Banded,
    pub reference: ReferenceSystem,
    pub reference_energies: Vec<ArrayEnergy>,
}

/// `energyRatio`: the electricity term of the land equivalent ratio, for arrays whose years under
/// `options` are `agrivoltaic`. `positions` is the SPA at each of the weather's instants, as
/// `chain_hours` takes it.
///
/// The midpoint is the arrays' energy per land area over the sole-use reference's. Its band
/// widens by the reference definition, the row-shading model and the spread measured by running
/// both arrays and references through the other cell-temperature model, in that order
pub fn energy_ratio(
    arrays: &[PvArray],
    agrivoltaic: &[ArrayEnergy],
    latitude_deg: f64,
    weather: &WeatherYear,
    positions: &[SolarPosition],
    options: &PvChainOptions,
) -> EnergyRatioResult {
    let reference_run = reference_options(options);
    let references: Vec<ArrayEnergy> = arrays
        .iter()
        .map(|array| {
            run_annual_chain_for(
                &reference_array(array, latitude_deg),
                weather,
                positions,
                &reference_run,
                latitude_deg,
            )
        })
        .collect();
    let midpoint = energy_ratio_midpoint(agrivoltaic, &references);

    let alternate = PvChainOptions {
        cell_temperature_model: match options.cell_temperature_model {
            CellTemperatureModel::Faiman => CellTemperatureModel::Sapm,
            CellTemperatureModel::Sapm => CellTemperatureModel::Faiman,
        },
        ..options.clone()
    };
    let alternate_reference = reference_options(&alternate);
    let alternate_arrays: Vec<ArrayEnergy> = arrays
        .iter()
        .map(|array| run_annual_chain_for(array, weather, positions, &alternate, latitude_deg))
        .collect();
    let alternate_references: Vec<ArrayEnergy> = arrays
        .iter()
        .map(|array| {
            run_annual_chain_for(
                &reference_array(array, latitude_deg),
                weather,
                positions,
                &alternate_reference,
                latitude_deg,
            )
        })
        .collect();
    let alternate_ratio = energy_ratio_midpoint(&alternate_arrays, &alternate_references);
    let model_spread = if midpoint > 0.0 {
        (alternate_ratio - midpoint).abs() / (2.0 * midpoint)
    } else {
        0.0
    };

    let cell_temperature_contribution = UncertaintyContribution {
        source: UncertaintySource::OpticalGeometry,
        half_width_fraction: model_spread,
        note: format!(
            "Measured spread between the Faiman and Sandia cell-temperature models, {} percent of the ratio. It's small because both systems are run through the same model",
            to_fixed(model_spread * 200.0, 2)
        ),
    };

    let ratio = [
        reference_definition_contribution(),
        row_shading_contribution(arrays),
        cell_temperature_contribution,
    ]
    .into_iter()
    .fold(
        banded(
            interval(midpoint, midpoint),
            0.8,
            IntervalKind::Range,
            UncertaintySource::OpticalGeometry,
            Vec::new(),
        ),
        |band, contribution| widen_band(&band, contribution),
    );

    EnergyRatioResult {
        ratio,
        reference: ReferenceSystem {
            ground_cover_ratio: REFERENCE_GROUND_COVER_RATIO,
            tilt_deg: reference_tilt_deg(latitude_deg),
            surface_azimuth_deg: reference_azimuth_deg(latitude_deg),
            dc_ac_ratio: REFERENCE_DC_AC_RATIO,
            definition: REFERENCE_DEFINITION.to_owned(),
            annual_ac_kwh_per_m2_land: energy_per_land_area(&references),
        },
        reference_energies: references,
    }
}
