//! The seeded draw every replay depends on, the hidden truth of a folklore claim, the effect size a
//! true claim borrows and the comparison a trial is read against, from
//! `src/simulation/evidence.ts`.
//!
//! Decision Record 14.3 makes the simulation the one place a grade D or E claim acts. Whether it's
//! true in a garden is a seeded draw at even odds, made once and never shown, and where it's true
//! its size is the median measured effect of the A and B rules of its kind that move what it acts
//! on the way their valence says, so no effect size is invented

use serde::{Deserialize, Serialize};

use crate::band::band_midpoint;
use crate::types::{
    CompanionRuleCore, FolkloreCompanionRule, OutcomeKind, PlantingOutcome, ScorableCompanionRule,
    SeasonReport, Valence,
};

// the four multipliers as JavaScript writes them. `Math.imul` reads each as an `i32`, so the one
// past `i32::MAX` is cast where it's used
const MIX_A: u32 = 374_761_393;
const MIX_B: u32 = 668_265_263;
const MIX_C: u32 = 2_246_822_519;
const SCRAMBLE: u32 = 1_274_126_177;

/// A seeded draw in [0, 1) from three integers, so a garden replays exactly and a trial can't be
/// re-rolled by asking again. xorshift over a linear mix: nothing here needs to be better than
/// uniform and stable.
///
/// The TypeScript's `unit` bit for bit. Each `Math.imul` is a wrapping `i32` multiply, which
/// reads 2246822519 as -2048144777. The three products add exactly, as an `i64` here and as a
/// double there, and reduce modulo 2^32 as `>>> 0` does. From there on `^`, `>>>` and
/// `Math.imul` give the bits `u32` arithmetic gives
pub fn unit(a: i32, b: i32, c: i32) -> f64 {
    let mix = i64::from(a.wrapping_mul(MIX_A as i32))
        + i64::from(b.wrapping_mul(MIX_B as i32))
        + i64::from(c.wrapping_mul(MIX_C as i32));
    let mut x = mix as u32;
    x ^= x >> 13;
    x = x.wrapping_mul(SCRAMBLE);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

/// A stable integer for a string, so a rule or a planting can take part in a draw.
///
/// The TypeScript walks UTF-16 code units with `charCodeAt`, so this walks `encode_utf16`, and a
/// character outside the Basic Multilingual Plane counts as its two surrogates. The `| 0` after
/// each step is the `i32` wrap
pub fn code_of(text: &str) -> i32 {
    text.encode_utf16().fold(0, |code: i32, code_unit| {
        code.wrapping_mul(31).wrapping_add(i32::from(code_unit))
    })
}

/// Whether a claim the evidence can't settle happens to be true in this garden.
///
/// Rolled once per garden from its seed, at even odds because nobody has measured the odds, then
/// kept fixed and hidden (Decision Record 14.3). A grade D or E rule is a hypothesis a grower can
/// test in play, and neither the simulation nor the repository knows the answer in advance. A
/// claim with a paper against it is false in every garden, because that isn't an open question.
///
/// `seed` is the garden's `u32`, which `Math.imul` reads as the `i32` the cast here makes
pub fn hidden_truth(rule: &FolkloreCompanionRule, seed: u32) -> bool {
    rule.contradicted_by.is_empty() && unit(seed as i32, code_of(&rule.id), 7) < 0.5
}

/// Whether a rule's notes say it adds no bonus, as the acid guild's do: the acid soil its two
/// shrubs share is already a pH term, so a true claim of it borrows nothing. The notes are the one
/// place the corpus says so, and a clause that says "adds no" and then "bonus" says it
fn adds_no_bonus(rule: &dyn CompanionRuleCore) -> bool {
    rule.notes().is_some_and(|notes| {
        notes.split(['.', ',']).any(|clause| {
            clause
                .find("adds no")
                .is_some_and(|at| clause[at..].contains("bonus"))
        })
    })
}

/// The measured rule a folklore claim borrows its size from where it happens to be true: the
/// median of the grade A and B rules it's handed of the claim's kind, and of its valence where it
/// states one. The corpus measured nothing about the claim itself, and the only alternative to
/// borrowing a measured size is inventing one.
///
/// The caller hands over the rules that can lend where the claim acts: those whose figure acts on
/// what the claim does and moves it the way their own valence says, since a folklore claim states
/// no sign of its own. A claim whose notes say it adds no bonus borrows nothing. `None` there, and
/// where no rule of its kind can lend, so a true claim does nothing the numbers can see.
///
/// The peers are put in order by `band_midpoint`, the twin of the TypeScript's
/// `unsafeBandMidpoint`, which Decision Record 7 keeps away from anything a grower reads. The sort
/// is stable, and an even count takes the lower of the middle two, as `Math.floor((length - 1) /
/// 2)` does. `rule` is read for its kind, valence and notes alone, so a rule of any grade will do
pub fn measured_effect_like<'a>(
    rule: &dyn CompanionRuleCore,
    scorable: impl IntoIterator<Item = &'a ScorableCompanionRule>,
) -> Option<&'a ScorableCompanionRule> {
    if adds_no_bonus(rule) {
        return None;
    }
    let kind = rule.kind();
    let valence = rule.valence();
    let mut peers: Vec<&ScorableCompanionRule> = scorable
        .into_iter()
        .filter(|peer| {
            peer.kind == kind && (valence == Valence::Neutral || peer.valence == valence)
        })
        .collect();
    // the TypeScript sorts by `a - b`, which reads -0 and +0 as equal, so adding 0.0 folds the two.
    // `total_cmp` is a total order, so no NaN can make the sort panic
    let midpoint = |peer: &ScorableCompanionRule| band_midpoint(&peer.effect) + 0.0;
    peers.sort_by(|a, b| midpoint(a).total_cmp(&midpoint(b)));
    let median = peers.len().checked_sub(1)? / 2;
    Some(peers[median])
}

/// Seasons of a trial before the literature is offered. Three, because a season is a year here and
/// the point is that a grower can't tell a hypothesis from the weather in one. It's a rule of the
/// mode, a whole count of seasons chosen on purpose
pub const TRIALS_TO_REVEAL: u32 = 3;

/// The two sides of a trial: the harvested plantings that ran a rule, and the harvested plantings
/// of the same seasons that didn't
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialComparison {
    pub tried_mean: f64,
    pub tried_plantings: u32,
    /// Zero where every harvested planting of those seasons ran the rule, and the mean is then 0
    pub without_mean: f64,
    pub without_plantings: u32,
}

/// 0 over no outcome, and otherwise summed from 0 in order, as `reduce` sums
fn mean_realized(outcomes: &[&PlantingOutcome]) -> f64 {
    if outcomes.is_empty() {
        return 0.0;
    }
    outcomes
        .iter()
        .fold(0.0, |total, outcome| total + outcome.realized)
        / outcomes.len() as f64
}

/// What a trial has to compare itself against, read back off the seasons already run.
///
/// Every planting a rule concerns runs it, so "the beds trying it made 65% of a full crop" is the
/// whole garden's number with nothing beside it unless a control group is built from the same
/// seasons. Where some beds didn't run it, `PlantingOutcome::tried` says which, and that's the
/// comparison. Where all of them did, saying so is the lesson, and an empty control group counts
/// as zero.
///
/// Harvested on both sides, because `tried` is only ever set on a harvested outcome and a frosted
/// or refused bed on the control side would answer a different question. Only the seasons that
/// ran the rule count, because the reason to compare inside one garden is that both sides stood in
/// the same weather. `None` where no season on record ran it at all
pub fn trial_comparison(reports: &[SeasonReport], rule_id: &str) -> Option<TrialComparison> {
    let ran = |outcome: &PlantingOutcome| outcome.tried.iter().any(|id| id == rule_id);
    let harvested: Vec<&PlantingOutcome> = reports
        .iter()
        .map(|report| {
            report
                .outcomes
                .iter()
                .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
                .collect::<Vec<_>>()
        })
        .filter(|outcomes| outcomes.iter().any(|outcome| ran(outcome)))
        .flatten()
        .collect();
    if harvested.is_empty() {
        return None;
    }
    let (tried, without): (Vec<&PlantingOutcome>, Vec<&PlantingOutcome>) =
        harvested.into_iter().partition(|outcome| ran(outcome));
    Some(TrialComparison {
        tried_mean: mean_realized(&tried),
        tried_plantings: tried.len() as u32,
        without_mean: mean_realized(&without),
        without_plantings: without.len() as u32,
    })
}
