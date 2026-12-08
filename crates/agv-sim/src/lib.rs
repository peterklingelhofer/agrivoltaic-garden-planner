//! The agrivoltaic garden planner's physics core.
//!
//! One implementation of the numbers, callable from the browser through wasm and from a native
//! binary directly. The physics here is the part of the application worth sharing with anything
//! else built on it, and a second hand-written copy of the Solar Position Algorithm would be a
//! second thing to be wrong.
//!
//! What is here is the whole light and energy path: solar geometry, beam/diffuse decomposition,
//! transposition, the array geometry and its shadows, sky view factors, and the PVWatts chain

/// The shape of every export the three wasm cores carry and every field their JSON requires, as one
/// number each core reports through `agv_abi_version` and the page checks against its own
/// (`WASM_ABI_VERSION` in `src/sim/rust-core-load.ts`).
///
/// The cores keep their file names across deploys, so a page loaded before one can fetch a core
/// built after it, and an export that gained a parameter then answers stale memory with no error.
/// Raise this with any change to an export or to a field a core requires, and raise the page's
/// `WASM_ABI_VERSION` in `src/sim/rust-core-load.ts` to match in the same change
pub const WASM_ABI_VERSION: u32 = 2;

pub mod coarse;
pub mod decomposition;
pub mod dirint_tables;
pub mod geom;
pub mod geometry;
pub mod math;
pub mod perez_tables;
pub mod pv;
pub mod shading;
pub mod snow;
pub mod solar;
pub mod spa_tables;
pub mod time;
pub mod transposition;
pub mod units;
pub mod viewfactor;

pub use decomposition::{
    clearness_index, decompose, decompose_with_closure, disc_dni, enforce_beam_consistency,
    enforce_component_consistency, engerer2_diffuse_fraction, erbs_diffuse_fraction,
    rederived_beam, select_decomposition_model, ClosureComponent, DecompositionModel,
    DecompositionSample, IrradianceComponents, BEAM_MIN_COS_ZENITH,
};
pub use solar::{
    irradiance_instants, kasten_young_air_mass, pressure_from_elevation, refraction_correction_deg,
    spa_position, Observer, SolarPosition,
};
pub use transposition::{
    hay_davies_transposition, isotropic_transposition, perez_sky_state, perez_transposition_1990,
    PerezSkyState, PoaComponents, TranspositionInput,
};
