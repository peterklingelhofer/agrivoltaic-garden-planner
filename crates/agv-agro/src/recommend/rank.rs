//! Stage 6 of Decision Record 10, from `src/recommend/stages/rank.ts`: the weights, the weighted
//! score and the order a bed's crops are listed in

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::cited::{unsourced_claim, Cited, DataTier};
use crate::types::{
    CropRecommendation, PipelineStage, RecommendationSet, RecommendationVerdict, ScoreBreakdown,
};

/// How much each term of a crop's fit counts toward its total
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreWeights {
    pub light: f64,
    pub climate: f64,
    pub soil: f64,
    pub interaction: f64,
    pub competition: f64,
    pub user_preference: f64,
}

/// `DEFAULT_WEIGHTS`, a design choice of this app with no study behind the numbers. The order says
/// what matters most for a bed. Light comes first, because the daily light integral is the gate
/// every other term sits behind and the one thing an array changes. Climate comes next, because a
/// crop outside its envelope fails whatever the light, and soil third, a texture and depth fit the
/// gardener can amend. Companion interaction and crowding are small because their evidence is thin
/// (Decision Record 11 grades most companion rules B or below), and the gardener's own preference
/// is a tie-break, so a favorite crop is never lifted over an unsuitable bed. The six sum to 1, so
/// a total reads as a fraction of the best possible fit. `weights_claim` declares them unsourced
/// so the choice shows on the sources step (Decision Record 23)
pub const fn default_weights() -> ScoreWeights {
    ScoreWeights {
        light: 0.35,
        climate: 0.25,
        soil: 0.15,
        interaction: 0.1,
        competition: 0.1,
        user_preference: 0.05,
    }
}

/// `WEIGHTS_CLAIM`: the default weights as an unsourced claim, its justification word for word
pub fn weights_claim() -> Cited<ScoreWeights> {
    unsourced_claim(
        default_weights(),
        "The ranking weights (light 0.35, climate 0.25, soil 0.15, companion interaction 0.1, crowding 0.1, preference 0.05) are a design choice of this app. No cited study sets how much each of these terms should count for a garden bed",
        None,
    )
}

/// A crop's terms and their weighted total. The light fit and the shade-benefit bonus share the
/// light weight, and the competition penalty is the one term taken off. The sum runs left to right
/// in the TypeScript's order, so the total matches it to the bit. Eight arguments, the
/// TypeScript's own, so a call reads term for term against `pipeline.ts`
#[allow(clippy::too_many_arguments)]
pub fn score(
    light_fit: f64,
    shade_benefit_bonus: f64,
    climate_fit: f64,
    soil_fit: f64,
    interaction_bonus: f64,
    competition_penalty: f64,
    user_preference_match: f64,
    weights: &ScoreWeights,
) -> ScoreBreakdown {
    ScoreBreakdown {
        light_fit,
        shade_benefit_bonus,
        climate_fit,
        soil_fit,
        interaction_bonus,
        competition_penalty,
        user_preference_match,
        total: weights.light * (light_fit + shade_benefit_bonus)
            + weights.climate * climate_fit
            + weights.soil * soil_fit
            + weights.interaction * interaction_bonus
            - weights.competition * competition_penalty
            + weights.user_preference * user_preference_match,
    }
}

/// The figure a crop is ordered by within its verdict: its total, or -1 for an excluded crop
pub fn score_of(recommendation: &CropRecommendation) -> f64 {
    match &recommendation.outcome {
        RecommendationVerdict::Recommended { score, .. }
        | RecommendationVerdict::Marginal { score, .. } => score.total,
        RecommendationVerdict::Excluded { .. } => -1.0,
    }
}

/// `VERDICT_ORDER`: recommended first, then marginal, then excluded
pub const fn verdict_order(verdict: &RecommendationVerdict) -> u32 {
    match verdict {
        RecommendationVerdict::Recommended { .. } => 0,
        RecommendationVerdict::Marginal { .. } => 1,
        RecommendationVerdict::Excluded { .. } => 2,
    }
}

/// `TIER_ORDER`: a measured figure before a class-level inference
const fn tier_order(tier: DataTier) -> u32 {
    match tier {
        DataTier::A => 0,
        DataTier::B => 1,
        DataTier::C => 2,
    }
}

/// The higher score first, with two scores within 1e-9 of each other tied, so a difference in the
/// last bits of two sums never decides an order. The planner's own sort reads it too
pub(super) fn higher_score_first(a: f64, b: f64) -> Ordering {
    let delta = b - a;
    if delta.abs() > 1e-9 {
        if delta > 0.0 {
            Ordering::Greater
        } else {
            Ordering::Less
        }
    } else {
        Ordering::Equal
    }
}

/// Deterministic ordering: the verdict, then the score, then the evidence behind the crop's light
/// threshold (a measured figure before a class-level inference), then the crop id, so two runs over
/// the same input always produce the same list.
///
/// The evidence tie-break answers a frost-free site, where twenty-odd crops of the kind a grower
/// asked for all fit the light, the climate and the soil and tie on score. Among equals, the ones
/// whose light needs were measured are listed first, and the list says so (Decision Record 25).
///
/// The sort is stable, as JavaScript's is. The last tie-break is `localeCompare` in the TypeScript
/// and a byte comparison here, and the two agree on every catalog id: each is lowercase ASCII
/// letters, digits and hyphens, which the default collation orders as their bytes do, the hyphen
/// before the digits and the digits before the letters. They would part on two ids that differ in
/// case, which the catalog has none of, and under a browser locale that reorders the Latin letters.
/// The score's tolerance keeps the comparator a total order while no three scores chain within
/// 1e-9 of each other, which no catalog crop's score does. Past that, JavaScript returns some order
/// and the standard library's sort may panic
pub fn rank(
    candidates: Vec<CropRecommendation>,
    tier_of: impl Fn(&str) -> DataTier,
) -> RecommendationSet {
    let mut ranked = candidates;
    ranked.sort_by(|a, b| {
        verdict_order(&a.outcome)
            .cmp(&verdict_order(&b.outcome))
            .then_with(|| higher_score_first(score_of(a), score_of(b)))
            .then_with(|| tier_order(tier_of(&a.crop_id)).cmp(&tier_order(tier_of(&b.crop_id))))
            .then_with(|| a.crop_id.cmp(&b.crop_id))
    });
    RecommendationSet {
        bed_id: ranked
            .first()
            .map_or_else(String::new, |first| first.bed_id.clone()),
        ranked,
        generated_at_stage: PipelineStage::Rank,
    }
}
