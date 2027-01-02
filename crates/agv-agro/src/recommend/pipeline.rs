//! Decision Record 10 in order, from `src/recommend/pipeline.ts`: every crop of the catalog through
//! the climate gate, the light gate, the soil and water stage, the space stage and the interactions
//! stage, then scored and ranked, one ranked set per bed. Stage 0, resolving the site, has run by
//! the time a `Site` exists. The crop-against-crop comparison of Decision Record 10b runs after
//! this and never re-gates a crop

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::cited::DataTier;
use crate::laub::laub_curve;
use crate::shade_response::{estimate_yield, YieldCaveat, YieldCaveatCode};
use crate::stages::{
    climate_gate, crowding_yield_penalty, ecocrop_score, interactions_stage, light_gate,
    soil_water_stage, space_stage, InteractionContext,
};
use crate::types::{
    partition_companion_rules, Bed, BedLight, CompanionRule, Crop, CropRecommendation,
    ExceedancePercentile, FunctionalGroups, GardenPlot, LimitingFactor, LimitingFactorKind,
    PartitionedCompanionRules, PipelineStage, PlantingScale, RecommendationSet,
    RecommendationVerdict, RotationConstraint, ScorableCompanionRule, Site,
};

use super::rank::{rank, score, ScoreWeights};
use super::wildlife::{no_wildlife_preference, wildlife_match, NativeRanges, WildlifePreference};

/// Everything one run reads, borrowed, so a caller planning a bed at a time hands the same catalog
/// and rules to every call
#[derive(Debug, Clone)]
pub struct PipelineInput<'a> {
    pub site: &'a Site,
    pub plot: &'a GardenPlot,
    /// One entry per bed to rank, in the order the sets come back. A bed the plot doesn't hold is
    /// skipped
    pub bed_light: &'a [BedLight],
    pub catalog: &'a [Crop],
    pub companion_rules: &'a [CompanionRule],
    pub rotation_constraints: &'a [RotationConstraint],
    /// The table a group endpoint of a companion rule resolves through. The TypeScript reads
    /// `FUNCTIONAL_GROUPS` as a module constant, and here it's the caller's copy of the resolved
    /// document's, as the interactions stage takes it
    pub functional_groups: &'a FunctionalGroups,
    pub frost_percentile: ExceedancePercentile,
    /// Required, as the TypeScript's type has it. The TypeScript also falls back to the default
    /// weights for a caller that leaves them out despite the type, which a Rust caller can't do
    pub weights: ScoreWeights,
    pub preferred_crop_ids: &'a [String],
    /// What the wildlife questions asked for, and the region the answer is judged against.
    /// Optional because most callers ask for nothing, and `None` asks for nothing
    pub wildlife: Option<WildlifePreference>,
    /// Where each crop grows wild, which the native half of the wildlife term reads
    pub native_ranges: &'a NativeRanges,
}

/// The year the space stage reads a crop's mature size at
pub const DEFAULT_TARGET_YEAR: f64 = 5.0;

/// Below this total the crop is reported as marginal
pub const MARGINAL_SCORE: f64 = 0.45;

/// `familyLookup`: the rotation rule reads families, and the history it reads holds ids. The first
/// crop of the catalog with the id answers, as `Array.find` does, and an id the catalog lacks
/// answers `None`
pub fn family_lookup(catalog: &[Crop]) -> impl Fn(&str) -> Option<String> + '_ {
    move |id| {
        catalog
            .iter()
            .find(|crop| crop.id == id)
            .map(|crop| crop.taxonomy.family.clone())
    }
}

/// What the rotation rule reads for the live ranking: nothing. Reading the bed's own plantings as
/// this year's history would make a bed holding tomato refuse tomato, pepper and potato as "grown
/// here too recently", and a bed holding Brussels sprouts refuse every other brassica: a grower
/// adding to a bed the app had just planted would meet "Not suited" beside the crop already growing
/// there. Rotation is a rule about what follows a crop, and the season simulation applies it from
/// its own records. What shares the bed this season is the companion stage's question, and the
/// family clash already answers it with a penalty
fn history_for() -> BTreeMap<u32, Vec<String>> {
    BTreeMap::new()
}

fn bed_for<'a>(plot: &'a GardenPlot, bed_id: &str) -> Option<&'a Bed> {
    plot.beds.iter().find(|bed| bed.id == bed_id)
}

fn excluded(limiting: LimitingFactor) -> RecommendationVerdict {
    RecommendationVerdict::Excluded { limiting }
}

/// A stage's refusal, which the TypeScript acts on only when it names its cause:
/// `!outcome.passed && outcome.limiting !== null`
fn refusal(passed: bool, limiting: Option<&LimitingFactor>) -> Option<LimitingFactor> {
    if passed {
        None
    } else {
        limiting.cloned()
    }
}

/// The caveat a crop whose light threshold is a Tier C inference carries on its yield band. It
/// stays apart from the yield model's `weak-evidence-base`, which is about the Laub curve's own
/// study count, where this one is about the DLI threshold being inferred from the crop's sun-hour
/// class. A crop can carry both at once, and one shared code would duplicate a list key in the
/// interface
fn tier_c_caveats(crop: &Crop) -> Vec<YieldCaveat> {
    if crop.light.dli_min_mol_m2_day.tier() == Some(DataTier::C) {
        vec![YieldCaveat {
            code: YieldCaveatCode::TierCInference,
            message: "The DLI threshold for this crop is inferred from its sun-hour class. Treat the number itself as provisional".to_owned(),
        }]
    } else {
        Vec::new()
    }
}

/// `[...new Set(applied.flatMap((rule) => rule.scope.requiresManagement))]`: each precondition
/// once, in the order the rules first name it
fn requires_management_of(applied: &[&ScorableCompanionRule]) -> Vec<String> {
    let mut requirements: Vec<String> = Vec::new();
    for requirement in applied
        .iter()
        .flat_map(|rule| &rule.scope.requires_management)
    {
        if !requirements.contains(requirement) {
            requirements.push(requirement.clone());
        }
    }
    requirements
}

/// Decision Record 10, stages 1 to 6, for every bed the light names, each bed's crops in the
/// catalog's order through the stages and then ranked. A crop leaves at the first stage that
/// refuses it, and every exclusion carries a limiting factor: there are no silent drops
pub fn run_recommendation_pipeline(input: &PipelineInput) -> Vec<RecommendationSet> {
    let PartitionedCompanionRules {
        scorable,
        experimental,
        folklore,
    } = partition_companion_rules(input.companion_rules);
    let preferred: HashSet<&str> = input
        .preferred_crop_ids
        .iter()
        .map(String::as_str)
        .collect();
    let family_of = family_lookup(input.catalog);
    // the evidence behind each crop's light threshold, the tie-break among equal scores. A later
    // crop with the same id overwrites an earlier one, as building a `Map` does. The catalog types
    // every threshold as a sourced record, so the `None` of an unsourced one never comes from it
    let tiers: HashMap<&str, Option<DataTier>> = input
        .catalog
        .iter()
        .map(|crop| (crop.id.as_str(), crop.light.dli_min_mol_m2_day.tier()))
        .collect();
    let tier_of_crop = |id: &str| tiers.get(id).copied().flatten().unwrap_or(DataTier::C);
    let wildlife = input
        .wildlife
        .clone()
        .unwrap_or_else(no_wildlife_preference);
    let history = history_for();
    let mut sets = Vec::with_capacity(input.bed_light.len());

    for light in input.bed_light {
        let Some(bed) = bed_for(input.plot, &light.bed_id) else {
            continue;
        };
        let selected: Vec<&Crop> = input
            .catalog
            .iter()
            .filter(|crop| {
                bed.plantings
                    .iter()
                    .any(|planting| planting.crop_id == crop.id)
            })
            .collect();
        let mut candidates = Vec::with_capacity(input.catalog.len());

        for crop in input.catalog {
            let climate = climate_gate(crop, input.site, input.frost_percentile);
            let lit = light_gate(crop, light, input.site, input.frost_percentile);
            // `base` in the TypeScript: what every candidate carries, whatever its verdict
            let candidate = |outcome: RecommendationVerdict| CropRecommendation {
                crop_id: crop.id.clone(),
                cultivar_id: None,
                bed_id: light.bed_id.clone(),
                light: lit.light.clone(),
                supporting_rules: Vec::new(),
                requires_management: Vec::new(),
                outcome,
            };

            if let Some(limiting) = refusal(climate.passed, climate.limiting.as_ref()) {
                candidates.push(candidate(excluded(limiting)));
                continue;
            }
            if let Some(limiting) = refusal(lit.passed, lit.limiting.as_ref()) {
                candidates.push(candidate(excluded(limiting)));
                continue;
            }

            let soil = soil_water_stage(crop, bed, input.site);
            if let Some(limiting) = refusal(soil.passed, soil.limiting.as_ref()) {
                candidates.push(candidate(excluded(limiting)));
                continue;
            }

            let space = space_stage(crop, bed, &input.plot.arrays, DEFAULT_TARGET_YEAR);
            if let Some(limiting) = refusal(space.passed, space.limiting.as_ref()) {
                candidates.push(candidate(excluded(limiting)));
                continue;
            }

            let context = InteractionContext {
                candidate: crop,
                selected: &selected,
                history_by_year: &history,
                family_of: &family_of,
                koppen_code: &input.site.koppen_code,
                scale: PlantingScale::Bed,
                functional_groups: input.functional_groups,
            };
            let interactions = interactions_stage(
                &context,
                &scorable,
                &experimental,
                &folklore,
                input.rotation_constraints,
            );
            if let Some(limiting) = refusal(interactions.passed, interactions.limiting.as_ref()) {
                candidates.push(candidate(excluded(limiting)));
                continue;
            }

            let climate_score = ecocrop_score(
                crop,
                input.site,
                input.frost_percentile,
                bed.irrigation.available,
            );
            let breakdown = score(
                lit.fit,
                lit.shade_benefit_bonus,
                climate_score.overall,
                soil.fit,
                interactions.bonus,
                interactions.penalty + soil.drought_penalty,
                // The strongest thing the grower asked for about this crop. Naming a crop outright
                // and asking for natives are the same kind of request, so they share the one
                // preference weight, and never stack into a term that could outrank whether the
                // plant can grow in the light it has
                f64::max(
                    if preferred.contains(crop.id.as_str()) {
                        1.0
                    } else {
                        0.0
                    },
                    wildlife_match(crop, &wildlife, input.native_ranges).unwrap_or(0.0),
                ),
                &input.weights,
            );

            // the light gate's note goes with the caller's caveats, and holds nothing back
            let mut caveats = tier_c_caveats(crop);
            caveats.extend(lit.note.clone());
            let estimate = estimate_yield(
                &crop.id,
                &light.bed_id,
                &laub_curve(crop.laub_group, crop.laub_group_note.as_deref()),
                lit.light.cumulative_rsr,
                crowding_yield_penalty(space.crowding_index),
                input.site.water_limitation.limited,
                &caveats,
                crop.full_sun_yield
                    .as_ref()
                    .map(|full_sun| &full_sun.record),
            );

            // A climate fit under the marginal line holds a crop back on its own, whatever the
            // light and the soil add up to. The total is a weighted sum, so without this a bed that
            // lit and drained a woodland herb well would carry it to recommended at Mumbai on a
            // climate fit of 0.05: the hottest month sits a fraction inside its envelope, the gate
            // passes, and the other terms outvote it. Liebig's law decides the gate. This is the
            // same law at the verdict, and it names the limb of the envelope that bites (Decision
            // Record 25)
            let climate_limit = (climate_score.overall < MARGINAL_SCORE).then(|| LimitingFactor {
                stage: PipelineStage::ClimateGate,
                cause: LimitingFactorKind::FaoEcocrop {
                    parameter: climate_score.limiting_parameter,
                },
                membership: climate_score.overall,
                explanation: format!(
                    "The site sits at the edge of this crop's ECOCROP {} envelope",
                    climate_score.limiting_parameter.as_str()
                ),
            });
            // a shallow bed limits a crop (`ROOT_DEPTH_FLOOR_M`), so the space stage's factor joins
            // the chain of what holds a passing crop back
            let limiting = climate_limit
                .or(soil.limiting)
                .or(space.limiting)
                .or(interactions.limiting.clone());
            let outcome = if breakdown.total >= MARGINAL_SCORE && limiting.is_none() {
                RecommendationVerdict::Recommended {
                    score: breakdown,
                    estimate,
                }
            } else {
                RecommendationVerdict::Marginal {
                    score: breakdown,
                    estimate,
                    limiting: limiting.unwrap_or_else(|| LimitingFactor {
                        stage: PipelineStage::Rank,
                        cause: LimitingFactorKind::LowCombinedScore,
                        membership: breakdown.total,
                        explanation: "Nothing excludes this crop, but its combined fit is low enough that better options exist for this bed".to_owned(),
                    }),
                }
            };
            let requires_management = requires_management_of(&interactions.applied);
            candidates.push(CropRecommendation {
                supporting_rules: interactions.applied.into_iter().cloned().collect(),
                requires_management,
                ..candidate(outcome)
            });
        }

        sets.push(RecommendationSet {
            bed_id: light.bed_id.clone(),
            ..rank(candidates, tier_of_crop)
        });
    }

    sets
}
