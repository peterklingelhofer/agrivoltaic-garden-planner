//! The agrivoltaic garden planner's crop science.
//!
//! One implementation of what the planner says about a crop under panels: the shade response,
//! the water balance, heat and frost, and the season run forward. The physics of the light is
//! `agv-sim`, and this crate reads its figures and answers the agronomic questions. Shared by
//! the web app (through `agv-agro-web`) and the game, so there's one set of numbers to be wrong.
//!
//! Plain data in, plain data out. No engine types, no globals beyond parsed tables, and no I/O
//! except `place::load_place`, which reads a place's files for the game and is left out of the
//! wasm build

pub mod band;
pub mod calendar;
pub mod cited;
pub mod clock;
pub mod energy;
pub mod json;
pub mod laub;
pub mod place;
pub mod recommend;
pub mod shade_response;
pub mod simulation;
pub mod site;
pub mod stages;
mod text;
pub mod types;
pub mod water;

pub use agv_sim::WASM_ABI_VERSION;
pub use band::{
    band_half_width, band_midpoint, banded, interval, widen_band, Banded, Interval, IntervalKind,
    LandEquivalentRatio, UncertaintyContribution, UncertaintySource,
};
pub use cited::{cited_derived, cited_verbatim, unsourced_claim, Cited, DataTier};
pub use laub::{
    laub_curve, laub_study_count, LaubAnchor, LaubCoefficients, LaubCropGroup, LaubCurve,
    LaubIntervalKind,
};
pub use shade_response::{
    crop_response_contribution, crowding_contribution, estimate_yield, interpolate_laub_anchors,
    land_equivalent_ratio, land_equivalent_ratio_intervals, laub_central_relative_yield,
    laub_relative_yield, seasonal_par_claim, seasonal_par_contribution, Interpolated, LerIntervals,
    YieldCaveat, YieldCaveatCode, YieldEstimate, SEASONAL_PAR_HALF_WIDTH,
    WEAK_EVIDENCE_STUDY_COUNT,
};
