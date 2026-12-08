//! The PV energy report, the driver over the physics' annual chain that the planner's energy panel
//! and the season both read, the season for its electricity term and for the AC generation its
//! economy block prices (Decision Record 14.2). Ported from `src/sim/pv/report.ts`, `ler.ts`,
//! `provenance.ts` and the options in `chain.ts`.
//!
//! The chain's arithmetic is `agv_sim::pv::chain::run_annual_chain`, called directly, so nothing
//! here is physics: the settings for one garden, the solar position and the hours the chain reads,
//! the plot's sums, the sole-use reference behind the land equivalent ratio (Decision Record 2.8)
//! and the provenance the panel prints. The TypeScript stays this round, and its chain still
//! crosses into the same Rust through `agv_annual_chain`

mod ler;
mod options;
mod provenance;
mod report;

pub use ler::{
    energy_ratio, energy_ratio_midpoint, no_array_energy_ratio, reference_array,
    reference_azimuth_deg, reference_definition_contribution, reference_tilt_deg,
    row_shading_contribution, EnergyRatioResult, REFERENCE_DC_AC_RATIO, REFERENCE_DEFINITION,
    REFERENCE_GCR_BOUNDS, REFERENCE_GROUND_COVER_RATIO, REFERENCE_MAX_TILT_DEG,
    REFERENCE_MIN_TILT_DEG,
};
pub use options::{chain_options_for, default_pv_chain_options};
pub use provenance::pv_chain_provenance;
pub use report::{
    chain_hours, observer_for, pv_energy_report, resolved_year, run_annual_chain_for, SEA_LEVEL_M,
};
