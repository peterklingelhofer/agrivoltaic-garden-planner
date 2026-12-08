//! The recommendation pipeline that runs the stages in order and ranks what they leave, ported from
//! `src/recommend/`: `pipeline.ts` (the order of the stages, the score and the verdict),
//! `stages/rank.ts` (the weights and the ordering), `wildlife.ts` (the preference term the wildlife
//! questions add), `surroundings.ts` (the share of light what stands around a space takes before a
//! bed's light is ranked) and `auto.ts` (each bed's ranking beside its calendar).
//!
//! Each function does the TypeScript's arithmetic in the TypeScript's order, and each sentence a
//! grower reads is the TypeScript's word for word. The tables the TypeScript reads as module
//! constants, the companion rules' functional groups and the native ranges, are arguments, because
//! the library reads no file

mod auto;
mod pipeline;
mod rank;
mod surroundings;
mod wildlife;

pub use auto::{
    auto_recommend, calendar_confidence, limiting_of, plan_bed, AutoRecommendInput, BedPlan,
    CropPlan, GardenPlan, COMFORTABLE_SLACK_DAYS, INDOOR_START_CONFIDENCE, NO_THERMAL_CONFIDENCE,
    TIGHT_FIT_CONFIDENCE,
};
pub use pipeline::{
    family_lookup, run_recommendation_pipeline, PipelineInput, DEFAULT_TARGET_YEAR, MARGINAL_SCORE,
};
pub use rank::{
    default_weights, rank, score, score_of, verdict_order, weights_claim, ScoreWeights,
};
pub use surroundings::{
    answers_in_force, drawn_phrase, shaded_by_surroundings, surroundings_claim,
    surroundings_in_force, surroundings_note, surroundings_shade, surroundings_share, SiteExposure,
    SurroundingsAnswers, SurroundingsShadeFigures,
};
pub use wildlife::{
    asks_anything, is_native_in, no_wildlife_preference, wildlife_match, NativeRanges,
    ResolvedNativeRanges, WildlifePreference,
};
