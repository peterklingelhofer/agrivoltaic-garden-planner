//! The recommendation pipeline's stages that the season simulation reads, ported from
//! `src/recommend/stages/`. Decision Record 10 orders the pipeline: the climate gate is stage 1
//! (hardiness, chill, degree-days, day length, the ECOCROP envelope, the cold winter), the light
//! gate stage 2 (the season's light against the crop's floor, ceilings and design limit), the
//! soil and water stage 3 (pH and the drought penalty), the space stage is stage 4, the mature
//! footprint and the roots against the bed, and the interactions stage is stage 5, rotation as a
//! hard constraint and companions as a soft score.
//!
//! Each stage is a plain function of its inputs, as the TypeScript's are, and each sentence a
//! grower reads is the TypeScript's word for word

mod climate;
mod interactions;
mod light;
mod membership;
mod soil_water;
mod space;

pub use climate::{
    chill_gate, chill_metric_label, climate_fit, climate_gate, cold_winter_gate, ecocrop_gate,
    ecocrop_score, growing_season_mean_temp_c, growing_window_for, hardiness_gate, is_perennial,
    mirror_growing_window, photoperiod_gate, season_gdd_available, season_gdd_gate,
    season_gdd_needed, season_length_days, season_risk, short_days_from, site_extreme_min_c,
    GateOutcome, CHILL_CEILING_C, PASSED,
};
pub use interactions::{
    grade_weight, interactions_stage, rotation_violation, rule_applies_in_context, rule_effect,
    InteractionContext, InteractionOutcome, RuleEffect, MAX_INTERACTION_BONUS,
};
pub use light::{
    dli_fit, light_for_crop, light_gate, rsr_within_design_ceiling, season_light_for,
    shade_benefit_bonus, shade_benefit_bonus_claim, LightGateOutcome, ShadeBenefitBonusFigures,
    HEAT_DAY_BONUS_SATURATION, HEAT_DAY_BONUS_THRESHOLD, MAX_SHADE_BENEFIT_BONUS,
};
pub use membership::{
    cycle_length_membership, ecocrop_membership, koppen_membership, trapezoid_membership,
    ByParameter, EcocropObservation, MembershipScore, CYCLE_MEMBERSHIP_AT_GMIN, ECOCROP_PARAMETERS,
};
pub use soil_water::{
    drought_penalty_for, dryness_of, hard_ph_constraint, hard_ph_envelope, soil_water_stage,
    SoilWaterOutcome, DRYNESS_FLOOR, HARD_PH_ENVELOPE_WIDTH, LIMED_BED_PH_MAX, LIMED_BED_PH_MIN,
    MAX_DROUGHT_PENALTY,
};
pub use space::{
    assign_canopy_tier, crowding_index, crowding_yield_penalty, mature_height_at, mature_width_at,
    max_crowding_yield_penalty, space_stage, SpaceOutcome, PANEL_SHADING_HEIGHT_FRACTION,
    ROOT_DEPTH_FLOOR_M,
};
