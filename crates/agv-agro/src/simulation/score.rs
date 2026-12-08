//! Where the garden stands after the seasons it has run, from `src/simulation/score.ts`: the mean
//! harvest share, the mean electricity share, their sum as a land equivalent ratio after Dupraz
//! et al. 2011, and the verdict, which names the largest cause of the loss when the beds fall
//! below the floor (Decision Records 12 and 14).
//!
//! No sentence names an interface, so the planner and the game print the same words. Means fold
//! from 0 in order, as `reduce` folds, and the mean of no value is `None`

use serde::{Deserialize, Serialize};

use super::coach::approx_percent;
use super::pests::pest_yield_loss;
use crate::band::{banded, interval, Banded, IntervalKind, UncertaintySource};
use crate::clock::math_round;
use crate::text::{percent, to_fixed};
use crate::types::{OutcomeKind, PlantingOutcome, SeasonReport};

/// Seasons before a standing is read. Five, so one bad year can't be the verdict on a garden and
/// one good one can't be either. A rule of the mode, a whole count with nothing measured behind
/// it
pub const SEASONS_TO_STAND: u32 = 5;

/// The share of a full crop the beds must average for the panels to count as sharing the ground
/// with them. Without a floor the ratio is won by covering every bed: the electricity term of a
/// dense array alone reaches 1.32, more than any crop costs it. With the floor, the question the
/// mode asks is the agrivoltaic one. Half, a rule this mode sets by design
pub const FOOD_FLOOR: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub seasons: u32,
    /// Mean harvest index over the seasons that had something in the ground, or `None` with none
    pub food: Option<f64>,
    /// Mean electricity share over the seasons that had panels, or `None` with none
    pub energy: Option<f64>,
    /// The land equivalent ratio after Dupraz et al. 2011, the crop partial plus the electricity
    /// partial. A band, because the crop partial is one: its bounds are the published bands the
    /// seasons carried per planting, averaged the way `food` averages the draws, with the
    /// electricity partial added to each. `None` until both terms exist
    pub ler: Option<Banded>,
    pub food_floor_held: bool,
    pub complete: bool,
    pub verdict: String,
}

fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    Some(values.iter().fold(0.0, |total, value| total + value) / values.len() as f64)
}

/// "1.1 to 1.4". One decimal, because a second would sit inside the band's own width, and one
/// figure where the two bounds round the same
pub fn ler_words(ler: &Banded) -> String {
    let low = to_fixed(ler.interval.lower, 1);
    let high = to_fixed(ler.interval.upper, 1);
    if low == high {
        low
    } else {
        format!("{low} to {high}")
    }
}

/// Every distinct way a planting fell short, pooled over the reports `shortfall_of` was given
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortfall {
    pub rotation: f64,
    pub climate_soil: f64,
    pub frost: f64,
    pub unripe: f64,
    pub shade: f64,
    /// Mean yield share lost to pests, over the plantings that were harvested
    pub pests: f64,
    /// Mean yield share lost to dry soil, over the plantings that were harvested
    pub drought: f64,
    /// Mean yield share left over once pests and drought are accounted for: the shade itself
    pub light: f64,
}

fn share_of(outcomes: &[&PlantingOutcome], kinds: &[OutcomeKind]) -> f64 {
    if outcomes.is_empty() {
        return 0.0;
    }
    outcomes
        .iter()
        .filter(|outcome| kinds.contains(&outcome.kind))
        .count() as f64
        / outcomes.len() as f64
}

/// How much of the planned harvest each cause cost, pooled over every report handed in.
///
/// Five causes are read off what never grew: a rotation refusal, a climate or soil gate, frost, a
/// season too short to mature the crop, and shade under the crop's own light minimum, each a share
/// of every planting planned. The other three are read off what a harvested planting brought in:
/// the published band for its shade already prices some loss in, so pests and drought come off
/// first, and what's left is that band's own cost, the shade the panels cast
pub fn shortfall_of(reports: &[SeasonReport]) -> Shortfall {
    let outcomes: Vec<&PlantingOutcome> =
        reports.iter().flat_map(|report| &report.outcomes).collect();
    let harvested: Vec<&PlantingOutcome> = outcomes
        .iter()
        .copied()
        .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
        .collect();
    let mean_over = |of: &dyn Fn(&PlantingOutcome) -> f64| {
        mean(
            &harvested
                .iter()
                .map(|outcome| of(outcome))
                .collect::<Vec<_>>(),
        )
        .unwrap_or(0.0)
    };
    Shortfall {
        rotation: share_of(&outcomes, &[OutcomeKind::Refused]),
        climate_soil: share_of(&outcomes, &[OutcomeKind::Climate, OutcomeKind::Soil]),
        frost: share_of(&outcomes, &[OutcomeKind::Frosted]),
        unripe: share_of(&outcomes, &[OutcomeKind::Unripe]),
        shade: share_of(&outcomes, &[OutcomeKind::TooDark]),
        pests: mean_over(&|outcome| pest_yield_loss(outcome.pest_pressure)),
        drought: mean_over(&|outcome| outcome.drought_penalty),
        light: mean_over(&|outcome| {
            f64::max(
                0.0,
                1.0 - outcome.realized
                    - pest_yield_loss(outcome.pest_pressure)
                    - outcome.drought_penalty,
            )
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShortfallCause {
    Rotation,
    Frost,
    Unripe,
    Pests,
    Drought,
    Shade,
}

/// Rounded to a whole planting: "12 of 33 plantings a season" reads, and "11.6 of 32.8" doesn't
fn per_season(total: usize, seasons: usize) -> f64 {
    if seasons == 0 {
        0.0
    } else {
        math_round(total as f64 / seasons as f64)
    }
}

fn rotation_verdict(reports: &[SeasonReport]) -> String {
    let outcomes: Vec<&PlantingOutcome> =
        reports.iter().flat_map(|report| &report.outcomes).collect();
    let refused = outcomes
        .iter()
        .filter(|outcome| outcome.kind == OutcomeKind::Refused)
        .count();
    format!(
        "Most of the loss was beds left empty by the rotation rule: {} of {} plantings a season on average. Give those crop families another bed, or plant an unrelated family there.",
        per_season(refused, reports.len()),
        per_season(outcomes.len(), reports.len()),
    )
}

/// Which cause the failing verdict names, the largest of the shares `shortfall_of` reads.
///
/// A climate or soil gate has no sentence of its own: neither names the panels, and both are rare
/// in a plan already ranked against this place. Shade wins a tie, first in the list and standing
/// in for the two gates, so a plot with nothing yet to explain a loss gets the shade sentence
fn dominant_cause(shortfall: &Shortfall) -> ShortfallCause {
    let ranked = [
        (
            ShortfallCause::Shade,
            shortfall
                .shade
                .max(shortfall.light)
                .max(shortfall.climate_soil),
        ),
        (ShortfallCause::Rotation, shortfall.rotation),
        (ShortfallCause::Frost, shortfall.frost),
        (ShortfallCause::Unripe, shortfall.unripe),
        (ShortfallCause::Pests, shortfall.pests),
        (ShortfallCause::Drought, shortfall.drought),
    ];
    let mut max = ranked[0];
    for entry in &ranked[1..] {
        if entry.1 > max.1 {
            max = *entry;
        }
    }
    max.0
}

/// The failing verdict's last sentence: the rotation rule's count, or `CAUSE_VERDICT`'s sentence
/// for the other causes
fn shortfall_verdict(reports: &[SeasonReport]) -> String {
    let sentence = match dominant_cause(&shortfall_of(reports)) {
        ShortfallCause::Rotation => return rotation_verdict(reports),
        ShortfallCause::Frost => {
            "Most of the loss was frost: sow later, harvest earlier, or choose hardier crops."
        }
        ShortfallCause::Unripe => {
            "Most of the loss was crops that ran out of season: pick faster ones or start them indoors."
        }
        ShortfallCause::Pests => "Most of the loss was pests, which the shade doesn't change.",
        ShortfallCause::Drought => {
            "Most of the loss was dry soil: water more, or catch the panel run-off."
        }
        ShortfallCause::Shade => {
            "The panels shade the beds too much: open the rows, or move the beds out from under them."
        }
    };
    sentence.to_owned()
}

/// Where the garden stands after the seasons it has run.
///
/// Read straight off the reports, in this app's own terms: a crop partial against the same crops
/// unshaded, an electricity partial against a sole-use solar plant on the same land, and their
/// sum. The floor is what makes this a standing: without it a solar farm wins by covering every
/// bed. The verdict names the term a reader can search, the number beside it, the citation after
/// the number, and the yield floor by its figure
pub fn standing_of(reports: &[SeasonReport]) -> Standing {
    let seasons = reports.len();
    let food = mean(
        &reports
            .iter()
            .filter_map(|report| report.harvest_index)
            .collect::<Vec<_>>(),
    );
    // a report stored before the term existed reads back without it, which isn't a share
    let energy = mean(
        &reports
            .iter()
            .filter_map(|report| report.energy_share)
            .collect::<Vec<_>>(),
    );
    // the published band at each planting's shade, averaged over every planting planned as the
    // harvest index averages the draws: a planting that grew nothing counts as zero at both bounds,
    // and only the seasons `food` counts are counted
    let food_bound = |edge: fn(&Banded) -> f64| {
        mean(
            &reports
                .iter()
                .filter(|report| report.harvest_index.is_some())
                .map(|report| {
                    mean(
                        &report
                            .outcomes
                            .iter()
                            .map(|outcome| outcome.band.as_ref().map_or(0.0, edge))
                            .collect::<Vec<_>>(),
                    )
                    .unwrap_or(0.0)
                })
                .collect::<Vec<_>>(),
        )
    };
    let food_lower = food_bound(|band| band.interval.lower);
    let food_upper = food_bound(|band| band.interval.upper);
    let ler = match (food, energy, food_lower, food_upper) {
        (Some(_), Some(energy), Some(lower), Some(upper)) => Some(banded(
            interval(lower + energy, upper + energy),
            0.95,
            IntervalKind::Confidence,
            UncertaintySource::CropResponse,
            Vec::new(),
        )),
        _ => None,
    };
    let food_floor_held = food.is_some_and(|food| food >= FOOD_FLOOR);
    let complete = seasons >= SEASONS_TO_STAND as usize;
    // says what is still waiting, because a bare "Results are read after 5 seasons" under a year
    // that has just printed its harvest reads as the harvest not counting
    let verdict = if !complete {
        format!(
            "{seasons} of {SEASONS_TO_STAND} seasons run. After {SEASONS_TO_STAND} seasons the standing says whether beds and panels together beat either one alone."
        )
    } else {
        match (food, energy, &ler) {
            (None, _, _) => format!(
                "{seasons} seasons run with nothing in the ground. Plant something, then run another season."
            ),
            (Some(food), Some(energy), Some(ler)) => {
                if food_floor_held {
                    format!(
                        "Over {seasons} seasons the beds averaged {} of full yield. The panels made {} of the electricity a solar farm on this land would. Land equivalent ratio {} (Dupraz et al. 2011). The beds stayed above the {} yield floor, so the panels share the ground.",
                        approx_percent(food),
                        percent(energy),
                        ler_words(ler),
                        percent(FOOD_FLOOR),
                    )
                } else {
                    format!(
                        "Over {seasons} seasons the beds averaged {} of full yield, below the {} yield floor. The panels made {} of the electricity a solar farm on this land would. {}",
                        approx_percent(food),
                        percent(FOOD_FLOOR),
                        percent(energy),
                        shortfall_verdict(reports),
                    )
                }
            }
            (Some(food), _, _) => format!(
                "Over {seasons} seasons the beds averaged {} of full yield. There are no panels on this plot, so there's no land equivalent ratio to report.",
                approx_percent(food),
            ),
        }
    };
    Standing {
        seasons: seasons as u32,
        food,
        energy,
        ler,
        food_floor_held,
        complete,
        verdict,
    }
}
