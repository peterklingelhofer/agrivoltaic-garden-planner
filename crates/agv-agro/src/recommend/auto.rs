//! The single entry point the front end calls the moment a site, a plot and a light solution
//! exist, from `src/recommend/auto.ts`: each bed's ranking beside the bed's calendar, every crop's
//! score discounted by how surely its calendar delivers. Pure and deterministic: same inputs, same
//! plan

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::calendar::{bed_calendar, BedCalendar, CalendarFeasibility, CropCalendar};
use crate::site::DEFAULT_FROST_PERCENTILE;
use crate::types::{
    BedLight, CompanionRule, Crop, CropRecommendation, ExceedancePercentile, FunctionalGroups,
    GardenPlot, LimitingFactor, RecommendationVerdict, RotationConstraint, Site,
};

use super::pipeline::{run_recommendation_pipeline, PipelineInput};
use super::rank::{default_weights, higher_score_first, score_of, verdict_order, ScoreWeights};
use super::wildlife::{NativeRanges, WildlifePreference};

/// The pipeline's input with the TypeScript's optional fields left open. A `None` reads the 20
/// percent frost level (`DEFAULT_FROST_PERCENTILE`), the default weights or no wildlife preference,
/// and an empty `preferred_crop_ids` stands for the TypeScript's absent one
#[derive(Debug, Clone)]
pub struct AutoRecommendInput<'a> {
    pub site: &'a Site,
    pub plot: &'a GardenPlot,
    pub bed_light: &'a [BedLight],
    pub catalog: &'a [Crop],
    pub companion_rules: &'a [CompanionRule],
    pub rotation_constraints: &'a [RotationConstraint],
    /// The table a group endpoint of a companion rule resolves through, as `PipelineInput` reads it
    pub functional_groups: &'a FunctionalGroups,
    pub frost_percentile: Option<ExceedancePercentile>,
    pub weights: Option<ScoreWeights>,
    pub preferred_crop_ids: &'a [String],
    pub wildlife: Option<WildlifePreference>,
    pub native_ranges: &'a NativeRanges,
}

/// One crop's ranking beside its calendar in one bed
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropPlan {
    pub recommendation: CropRecommendation,
    pub calendar: CropCalendar,
    /// The verdict's own limiting factor, `None` for every recommended crop. The TypeScript's doc
    /// promises one for anything short of a clean recommendation with a workable calendar, and its
    /// code, ported here, leaves a recommended crop's `None` whatever its calendar says
    pub limiting: Option<LimitingFactor>,
    /// The pipeline's score times the calendar's confidence, or -1 for an excluded crop
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedPlan {
    pub bed_id: String,
    pub ranked: Vec<CropPlan>,
    pub calendar: BedCalendar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GardenPlan {
    pub frost_percentile: ExceedancePercentile,
    pub beds: Vec<BedPlan>,
}

/// A calendar with this much room between its earliest and latest sowing is unhurried
pub const COMFORTABLE_SLACK_DAYS: f64 = 30.0;

/// What a fit with no room to spare keeps of its score, rising to all of it at
/// `COMFORTABLE_SLACK_DAYS`
pub const TIGHT_FIT_CONFIDENCE: f64 = 0.85;

/// What a crop that has to be started indoors keeps
pub const INDOOR_START_CONFIDENCE: f64 = 0.8;

/// What a crop with no thermal figures to date it by keeps
pub const NO_THERMAL_CONFIDENCE: f64 = 0.9;

/// How much of the pipeline score survives the calendar. A crop that can't finish or never sees its
/// DLI keeps none of it, and a comfortable fit outranks a fit that depends on sowing the one right
/// week
pub fn calendar_confidence(feasibility: &CalendarFeasibility) -> f64 {
    match feasibility {
        CalendarFeasibility::Fits { slack_days } => {
            TIGHT_FIT_CONFIDENCE
                + (1.0 - TIGHT_FIT_CONFIDENCE)
                    * (slack_days / COMFORTABLE_SLACK_DAYS).clamp(0.0, 1.0)
        }
        CalendarFeasibility::NeedsIndoorStart { .. } => INDOOR_START_CONFIDENCE,
        CalendarFeasibility::NoThermalData => NO_THERMAL_CONFIDENCE,
        CalendarFeasibility::SeasonTooShort { .. } | CalendarFeasibility::LightLimited { .. } => {
            0.0
        }
    }
}

/// The verdict's limiting factor, `None` for a recommended crop
pub fn limiting_of(recommendation: &CropRecommendation) -> Option<&LimitingFactor> {
    match &recommendation.outcome {
        RecommendationVerdict::Recommended { .. } => None,
        RecommendationVerdict::Marginal { limiting, .. }
        | RecommendationVerdict::Excluded { limiting } => Some(limiting),
    }
}

fn plan_score(recommendation: &CropRecommendation, calendar: &CropCalendar) -> f64 {
    let base = score_of(recommendation);
    if base < 0.0 {
        base
    } else {
        base * calendar_confidence(&calendar.feasibility)
    }
}

/// One bed, exposed on its own so a caller can walk the beds a chunk at a time and abandon the
/// walk between beds: nothing here holds state across calls. The plans are sorted again on the
/// verdict, the discounted score and the crop id, so the ranking's evidence tie-break doesn't carry
/// over, as it doesn't in the TypeScript. A crop the calendar has no entry for is left out
pub fn plan_bed(input: &AutoRecommendInput, light: &BedLight) -> BedPlan {
    let percentile = input.frost_percentile.unwrap_or(DEFAULT_FROST_PERCENTILE);
    let calendar = bed_calendar(input.site, light, input.catalog, percentile);
    // a later entry for the same crop overwrites an earlier one, as building a `Map` does
    let by_crop: HashMap<&str, &CropCalendar> = calendar
        .entries
        .iter()
        .map(|entry| (entry.crop_id.as_str(), entry))
        .collect();
    let set = run_recommendation_pipeline(&PipelineInput {
        site: input.site,
        plot: input.plot,
        bed_light: std::slice::from_ref(light),
        catalog: input.catalog,
        companion_rules: input.companion_rules,
        rotation_constraints: input.rotation_constraints,
        functional_groups: input.functional_groups,
        frost_percentile: percentile,
        weights: input.weights.unwrap_or_else(default_weights),
        preferred_crop_ids: input.preferred_crop_ids,
        wildlife: input.wildlife.clone(),
        native_ranges: input.native_ranges,
    })
    .into_iter()
    .next();

    let mut ranked: Vec<CropPlan> = Vec::new();
    for recommendation in set.map(|set| set.ranked).unwrap_or_default() {
        let Some(&entry) = by_crop.get(recommendation.crop_id.as_str()) else {
            continue;
        };
        ranked.push(CropPlan {
            limiting: limiting_of(&recommendation).cloned(),
            score: plan_score(&recommendation, entry),
            calendar: entry.clone(),
            recommendation,
        });
    }
    ranked.sort_by(|a, b| {
        verdict_order(&a.recommendation.outcome)
            .cmp(&verdict_order(&b.recommendation.outcome))
            .then_with(|| higher_score_first(a.score, b.score))
            .then_with(|| a.recommendation.crop_id.cmp(&b.recommendation.crop_id))
    });
    BedPlan {
        bed_id: light.bed_id.clone(),
        ranked,
        calendar,
    }
}

/// Every bed the light names, each planned by `plan_bed`, at the frost level the input names or
/// the default one
pub fn auto_recommend(input: &AutoRecommendInput) -> GardenPlan {
    GardenPlan {
        frost_percentile: input.frost_percentile.unwrap_or(DEFAULT_FROST_PERCENTILE),
        beds: input
            .bed_light
            .iter()
            .map(|light| plan_bed(input, light))
            .collect(),
    }
}
