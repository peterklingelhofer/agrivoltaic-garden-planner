//! What the plants around a candidate do to it, from `src/recommend/stages/interactions.ts`:
//! rotation as a hard constraint, the A and B companion rules as a soft score, and a shared family
//! as a mark against it.
//!
//! Decision Record 11 lets only grade A and B rules score, and `docs/ARCHITECTURE.md` 3.4 has the
//! types enforce it, so the stage takes its scorable rules as `ScorableCompanionRule` alone. The C,
//! D and E rules it's handed pass through untouched, for the panels that show them

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::band::band_midpoint;
use crate::types::{
    rule_endpoint_matches, CompanionRuleCore, Crop, ExperimentalCompanionRule,
    FolkloreCompanionRule, FunctionalGroups, InteractionDirection, LimitingFactor,
    LimitingFactorKind, PipelineStage, PlantingScale, RefType, RotationConstraint,
    ScorableCompanionRule, ScorableGrade,
};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractionOutcome<'r> {
    pub passed: bool,
    pub bonus: f64,
    pub penalty: f64,
    /// The scorable rules that fired, borrowed from the list the stage was handed
    pub applied: Vec<&'r ScorableCompanionRule>,
    /// Handed back as they came, as the TypeScript returns the arrays it was given
    pub experimental: &'r [ExperimentalCompanionRule],
    pub folklore: &'r [FolkloreCompanionRule],
    pub limiting: Option<LimitingFactor>,
}

/// What the stage knows about one candidate in one bed. Borrowed throughout, since the season
/// simulation builds one per planting from the same catalog and history
pub struct InteractionContext<'a> {
    pub candidate: &'a Crop,
    /// The crops already in the bed, one of which must stand at a rule's providing end
    pub selected: &'a [&'a Crop],
    /// The crop ids each earlier season grew in the bed, keyed by season. The season being planted
    /// isn't in it, and the latest key is the last season anything is known about
    pub history_by_year: &'a BTreeMap<u32, Vec<String>>,
    /// Which family a crop id in the history belongs to.
    ///
    /// A rotation constraint is published per FAMILY and the history holds crop ids, so without
    /// this a tomato after a potato read as a clean rotation: the same soil-borne wilt under two
    /// different ids. `None` for an id the catalog no longer carries. A function, as the
    /// TypeScript's is, so the caller decides how it looks an id up and the stage only asks
    pub family_of: &'a dyn Fn(&str) -> Option<String>,
    pub koppen_code: &'a str,
    pub scale: PlantingScale,
    /// The table a group endpoint resolves through. The TypeScript reads `FUNCTIONAL_GROUPS` as a
    /// module constant, and here it's the caller's copy of the resolved document's
    pub functional_groups: &'a FunctionalGroups,
}

/// Grade A rules carry full weight. Grade B is context-dependent and discounted. The TypeScript's
/// `GRADE_WEIGHT` record, as a function so no grade can miss a weight
pub const fn grade_weight(grade: ScorableGrade) -> f64 {
    match grade {
        ScorableGrade::A => 1.0,
        ScorableGrade::B => 0.6,
    }
}

pub const MAX_INTERACTION_BONUS: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleEffect {
    pub bonus: f64,
    pub penalty: f64,
}

/// The one place a scorable rule turns into numbers: the pair engine reads it too. The distance of
/// the effect band's midpoint from 1, weighted by grade, is a bonus for a helpful or neutral rule
/// and a penalty for a harmful one, and the rule's competition cost, weighted the same way, is a
/// penalty either way
pub fn rule_effect(rule: &ScorableCompanionRule) -> RuleEffect {
    let weight = grade_weight(rule.grade);
    let weighted = (band_midpoint(&rule.effect) - 1.0).abs() * weight;
    let competition = rule.competition_penalty * weight;
    if i8::from(rule.valence) >= 0 {
        RuleEffect {
            bonus: weighted,
            penalty: competition,
        }
    } else {
        RuleEffect {
            bonus: 0.0,
            penalty: weighted + competition,
        }
    }
}

fn stands_at(reference: &str, ref_type: RefType, crop: &Crop, groups: &FunctionalGroups) -> bool {
    rule_endpoint_matches(reference, ref_type, &crop.id, &crop.taxonomy.family, groups)
}

/// Whether the candidate stands at one end of the rule and a crop in the bed at the other.
///
/// A one-way rule reads one way round: the candidate at its object, a neighbor at its subject. A
/// mutual rule reads both ways round, and each way pairs the two ends, so two crops at the same
/// end don't fire it: sweet corn beside spring wheat has no legume in the bed. Nor does a crop
/// partner itself where both ends of a mutual rule could name it, as `family_clash` reads no crop
/// as clashing with itself
fn pairs_with_neighbor(
    rule: &dyn CompanionRuleCore,
    candidate: &Crop,
    selected: &[&Crop],
    groups: &FunctionalGroups,
) -> bool {
    let at_subject =
        |crop: &Crop| stands_at(rule.subject_ref(), rule.subject_ref_type(), crop, groups);
    let at_object =
        |crop: &Crop| stands_at(rule.object_ref(), rule.object_ref_type(), crop, groups);
    match rule.direction() {
        InteractionDirection::SubjectAffectsObject => {
            at_object(candidate) && selected.iter().any(|crop| at_subject(crop))
        }
        InteractionDirection::Mutual => {
            let partners = || selected.iter().filter(|crop| crop.id != candidate.id);
            (at_object(candidate) && partners().any(|crop| at_subject(crop)))
                || (at_subject(candidate) && partners().any(|crop| at_object(crop)))
        }
    }
}

/// Scope is a filter. A result from 1 ha corn plots in Kenya doesn't fire for a 2 square meter
/// raised bed in Ohio.
///
/// Any grade: the scoring stage only ever hands it A and B rules, but the season simulation asks
/// the same question of a folklore rule to know whether a grower has tried it, and one answer to
/// "does this rule concern these two plants here" is the point. A shape converts to the
/// `&dyn CompanionRuleCore` on its own, and a `CompanionRule` through `core()`
pub fn rule_applies_in_context(rule: &dyn CompanionRuleCore, context: &InteractionContext) -> bool {
    let scope = rule.scope();
    if !scope.valid_scales.contains(&context.scale) {
        return false;
    }
    if let Some(koppen) = &scope.valid_koppen_codes {
        if !koppen.iter().any(|code| code == context.koppen_code) {
            return false;
        }
    }
    pairs_with_neighbor(
        rule,
        context.candidate,
        context.selected,
        context.functional_groups,
    )
}

/// Rotation is a hard temporal constraint. Where rotation doesn't work at all, as with allium
/// white rot whose sclerotia survive 20 to 40 years, the crop is excluded indefinitely: there's no
/// real interval to offer.
///
/// The gap runs from the last season the family grew to the season after the latest one the
/// history knows, the season being planted
pub fn rotation_violation<'r>(
    context: &InteractionContext,
    rotation: &'r [RotationConstraint],
) -> Option<&'r RotationConstraint> {
    let family = context.candidate.taxonomy.family.as_str();
    let constraint = rotation.iter().find(|entry| entry.group_ref == family)?;
    let years: Vec<u32> = context.history_by_year.keys().rev().copied().collect();
    // any crop of the family: the pathogen the constraint names doesn't read labels
    let grew_here = |id: &String| {
        *id == context.candidate.id || (context.family_of)(id).as_deref() == Some(family)
    };
    let most_recent = years.iter().copied().find(|year| {
        context
            .history_by_year
            .get(year)
            .is_some_and(|ids| ids.iter().any(grew_here))
    })?;
    if !constraint.rotation_effective {
        return Some(constraint);
    }
    let latest = years.first().copied().unwrap_or(most_recent);
    let gap = latest - most_recent + 1;
    (gap < constraint.min_interval_years.unwrap_or(0)).then_some(constraint)
}

fn family_clash<'a>(context: &InteractionContext<'a>) -> Option<&'a Crop> {
    context.selected.iter().copied().find(|crop| {
        crop.id != context.candidate.id && crop.taxonomy.family == context.candidate.taxonomy.family
    })
}

/// Stage 5 of Decision Record 10. A rotation violation refuses the candidate outright. Otherwise
/// the scorable rules that apply here add their bonuses, capped at `MAX_INTERACTION_BONUS`, and
/// their penalties, and a crop of the candidate's own family in the bed costs 0.1 more and says
/// why
pub fn interactions_stage<'r>(
    context: &InteractionContext,
    scorable: &'r [ScorableCompanionRule],
    experimental: &'r [ExperimentalCompanionRule],
    folklore: &'r [FolkloreCompanionRule],
    rotation: &[RotationConstraint],
) -> InteractionOutcome<'r> {
    if let Some(violation) = rotation_violation(context, rotation) {
        let explanation = if violation.rotation_effective {
            format!(
                "{} needs a {} year gap between plantings of this family in the same bed",
                violation.pathogen,
                violation.min_interval_years.unwrap_or(0),
            )
        } else {
            format!(
                "{} persists {} to {} years and no rotation interval works. {}",
                violation.pathogen,
                violation.inoculum_persistence_years_low,
                violation.inoculum_persistence_years_high,
                violation.alternative_control.as_deref().unwrap_or(""),
            )
            .trim()
            .to_owned()
        };
        return InteractionOutcome {
            passed: false,
            bonus: 0.0,
            penalty: 0.0,
            applied: Vec::new(),
            experimental,
            folklore,
            limiting: Some(LimitingFactor {
                stage: PipelineStage::Interactions,
                cause: LimitingFactorKind::Rotation {
                    pathogen: violation.pathogen.clone(),
                },
                membership: 0.0,
                explanation,
            }),
        };
    }

    let applied: Vec<&ScorableCompanionRule> = scorable
        .iter()
        .filter(|rule| rule_applies_in_context(*rule, context))
        .collect();
    let mut bonus = 0.0;
    let mut penalty = 0.0;
    for rule in &applied {
        let effect = rule_effect(rule);
        bonus += effect.bonus;
        penalty += effect.penalty;
    }

    let clash = family_clash(context);
    if clash.is_some() {
        penalty += 0.1;
    }

    InteractionOutcome {
        passed: true,
        bonus: bonus.min(MAX_INTERACTION_BONUS),
        penalty,
        applied,
        experimental,
        folklore,
        limiting: clash.map(|crop| LimitingFactor {
            stage: PipelineStage::Interactions,
            cause: LimitingFactorKind::SharedPestOrPathogen {
                with_crop_id: crop.id.clone(),
            },
            membership: 0.8,
            explanation: format!(
                "Shares a family, and therefore pests and soil-borne pathogens, with {}",
                crop.label()
            ),
        }),
    }
}
