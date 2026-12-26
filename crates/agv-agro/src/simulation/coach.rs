//! What the season mode says out loud, from `src/simulation/coach.ts`: the label of each outcome,
//! the figures formatted once so every surface says them the same way, the one line a season gets
//! in the record, and the one sentence of advice read off the season just run (Decision Record
//! 14).
//!
//! No sentence names an interface, so the planner and the game print the same words. `money` isn't
//! ported: the TypeScript formats it with `Intl.NumberFormat` in the runtime's locale, which a Rust
//! port can't reproduce, and no season sentence, line, advice or verdict calls it, so the panel
//! formats money and the season never does. Its two figures and grouping are `approx_kwh`'s, which
//! is ported

use crate::clock::math_round;
use crate::text::{js_number, percent, to_fixed};
use crate::types::{Advice, GardenPlot, OutcomeKind, PlantingOutcome, SeasonReport, YearSummary};

/// `OUTCOME_LABEL`: what happened to a planting, in two or three words, for every surface that
/// names it
pub const fn outcome_label(kind: OutcomeKind) -> &'static str {
    match kind {
        OutcomeKind::Refused => "not planted, rotation rule",
        OutcomeKind::Climate => "not planted, climate limit",
        OutcomeKind::Soil => "not planted, soil limit",
        OutcomeKind::Frosted => "lost to frost",
        OutcomeKind::Unripe => "didn't mature in time",
        OutcomeKind::TooDark => "not planted, light limit",
        OutcomeKind::Unlit => "light not simulated yet",
        OutcomeKind::Harvested => "harvested",
    }
}

fn bed_label<'a>(plot: &'a GardenPlot, bed_id: &str) -> &'a str {
    plot.beds
        .iter()
        .find(|bed| bed.id == bed_id)
        .map_or("a bed that is no longer here", |bed| bed.label.as_str())
}

/// A harvest share to the nearest five percent. A season's harvest is one random draw inside a
/// published band, and "62%" reads as a measurement where "about 60%" reads as the draw it is
pub fn nearest_five_percent(value: f64) -> f64 {
    math_round(value * 20.0) * 5.0
}

pub fn approx_percent(value: f64) -> String {
    format!("about {}%", js_number(nearest_five_percent(value)))
}

/// A word character to JavaScript's `\b`: a letter, a digit or an underscore
fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// Thousands separated with commas, without asking for a locale the rest of the copy isn't in.
///
/// The TypeScript's `replace(/\B(?=(\d{3})+(?!\d))/g, ',')`: a comma at each place that follows a
/// word character and starts a run of digits whose length is a multiple of three, so "-1234"
/// reads "-1,234"
fn grouped(value: f64) -> String {
    let characters: Vec<char> = js_number(math_round(value)).chars().collect();
    let mut text = String::with_capacity(characters.len() + characters.len() / 3);
    for (index, &character) in characters.iter().enumerate() {
        if index > 0 && is_word(characters[index - 1]) {
            let run = characters[index..]
                .iter()
                .take_while(|next| next.is_ascii_digit())
                .count();
            if run > 0 && run % 3 == 0 {
                text.push(',');
            }
        }
        text.push(character);
    }
    text
}

pub fn kwh(value: f64) -> String {
    format!("{} kWh", grouped(value))
}

/// Rain in the unit a gardener in the United States reads it in, beside the millimeters
pub fn inches(mm: f64) -> String {
    to_fixed(mm / 25.4, if mm >= 254.0 { 0 } else { 1 })
}

/// How many digits of a money or energy figure this mode says out loud. Two, because every money
/// figure is an end of a band read off a national benchmark for systems a hundred times a
/// garden's size, and "$4,700" reads as the guess it is where "$4,712" reads as a quote
const MONEY_FIGURES: f64 = 2.0;

/// `value` to `figures` significant figures, and 0 for zero or a figure that isn't finite. The
/// exponent is a whole number, which JavaScriptCore raises by multiplication from 0 up and with
/// the platform's `pow` below, and `powf` is the platform's `pow`, exact for a power of ten up to
/// 10^22
fn to_significant_figures(value: f64, figures: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return 0.0;
    }
    let step = 10f64.powf(value.abs().log10().floor() - figures + 1.0);
    math_round(value / step) * step
}

/// A year of electricity to the same two figures, and "about" to say so: the figure is a model
/// chain run on one weather year, and "4,120 kWh" reads as a meter reading
pub fn approx_kwh(value: f64) -> String {
    format!(
        "about {} kWh",
        grouped(to_significant_figures(value, MONEY_FIGURES))
    )
}

/// One season, in one line, for the record of every season run.
///
/// The three facts the readouts give for the newest season, so season 4 against season 1
/// compares like with like, and the tail names what went wrong: a count of what didn't come in and
/// its commonest reason, which is what a changed layout is meant to move. The commonest is the
/// first to appear among equals, as the TypeScript's stable sort over the tally leaves it
pub fn season_line(report: &SeasonReport) -> String {
    let mut tally: Vec<(OutcomeKind, usize)> = Vec::new();
    for outcome in &report.outcomes {
        if outcome.kind == OutcomeKind::Harvested {
            continue;
        }
        match tally.iter_mut().find(|(kind, _)| *kind == outcome.kind) {
            Some(entry) => entry.1 += 1,
            None => tally.push((outcome.kind, 1)),
        }
    }
    let worst = tally.iter().fold(
        None,
        |worst: Option<&(OutcomeKind, usize)>, entry| match worst {
            Some(held) if held.1 >= entry.1 => Some(held),
            _ => Some(entry),
        },
    );
    let parts = [
        Some(match report.harvest_index {
            None => "nothing in the ground".to_owned(),
            Some(index) => format!("{} of full yield", approx_percent(index)),
        }),
        report.energy_kwh.map(approx_kwh),
        // label first: "not planted, climate limit (2 of 5)" reads, and "2 of 5 not planted" doesn't
        worst.map(|(kind, count)| {
            format!(
                "{} ({} of {})",
                outcome_label(*kind),
                count,
                report.outcomes.len()
            )
        }),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// "" for one and "s" for any other count, as the sentences below pluralize
fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

/// The harvested outcome that scores highest on `measure`, the first of equals, as the
/// TypeScript's `reduce` keeps the one it holds unless the next is strictly higher
fn worst_harvested(
    outcomes: &[PlantingOutcome],
    measure: impl Fn(&PlantingOutcome) -> f64,
) -> Option<&PlantingOutcome> {
    outcomes
        .iter()
        .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
        .fold(None, |worst, outcome| match worst {
            Some(held) if measure(outcome) > measure(held) => Some(outcome),
            Some(held) => Some(held),
            None => Some(outcome),
        })
}

/// One sentence about what to do next, read off the season itself.
///
/// A scripted tutorial goes stale the first time the rules move. Every branch here names a state
/// that is true of the season just run, so when a rule changes the sentence stops firing on its
/// own. The branches are in the order a grower would look: what the ground refused, what the
/// weather took, what the panels took, what the pests took, and only then how it went. The last is
/// a status line with no instruction in it, because a mode that always has an instruction for you
/// is one you aren't yet practicing in
pub fn advise(
    outcomes: &[PlantingOutcome],
    year: &YearSummary,
    plot: &GardenPlot,
    harvest_index: Option<f64>,
    energy_kwh: Option<f64>,
) -> Advice {
    if outcomes.is_empty() {
        return Advice {
            id: "plant".to_owned(),
            text: "Nothing is planted. Put a crop in a bed, then run a season.".to_owned(),
            bed_id: None,
        };
    }
    let of = |kind: OutcomeKind| -> Vec<&PlantingOutcome> {
        outcomes
            .iter()
            .filter(|outcome| outcome.kind == kind)
            .collect()
    };

    if let Some(refused) = of(OutcomeKind::Refused).first() {
        return Advice {
            id: "refused".to_owned(),
            text: format!(
                "A rotation rule blocked a planting in {}. {}. Move that crop family to another bed, or plant an unrelated family there.",
                bed_label(plot, &refused.bed_id),
                refused.explanation,
            ),
            bed_id: Some(refused.bed_id.clone()),
        };
    }

    let frosted = of(OutcomeKind::Frosted);
    if let Some(first) = frosted.first() {
        return Advice {
            id: "frosted".to_owned(),
            text: format!(
                "{} planting{} lost to frost. The last spring frost fell on day {} of the year and the first fall frost on day {}. Sow later, harvest earlier, or choose a frost-hardy crop.",
                frosted.len(),
                plural(frosted.len()),
                js_number(year.last_spring_freeze),
                js_number(year.first_fall_freeze),
            ),
            bed_id: Some(first.bed_id.clone()),
        };
    }

    let unripe = of(OutcomeKind::Unripe);
    if let Some(first) = unripe.first() {
        return Advice {
            id: "unripe".to_owned(),
            text: format!(
                "{} planting{} didn't mature before the first fall frost. This year had {} frost-free days. Sow earlier, set out transplants, or choose a faster crop.",
                unripe.len(),
                plural(unripe.len()),
                js_number(year.frost_free_days),
            ),
            bed_id: Some(first.bed_id.clone()),
        };
    }

    let dark = of(OutcomeKind::TooDark);
    if let Some(first) = dark.first() {
        let left_out = if dark.len() == 1 {
            "1 planting was left out because its bed is past the crop's light limit".to_owned()
        } else {
            format!(
                "{} plantings were left out because their beds are past the crops' light limits",
                dark.len(),
            )
        };
        return Advice {
            id: "too-dark".to_owned(),
            text: format!(
                "{left_out}. Choose a more shade-tolerant crop, or space the panel rows wider."
            ),
            bed_id: Some(first.bed_id.clone()),
        };
    }

    if let Some(eaten) = worst_harvested(outcomes, |outcome| outcome.pest_pressure) {
        if eaten.pest_pressure > 0.6 {
            return Advice {
                id: "pests".to_owned(),
                text: format!(
                    "Pest pressure reached {} in {}. Too much of this plot is one crop family. Plant an unrelated family in the beds around it, or undersow it.",
                    percent(eaten.pest_pressure),
                    bed_label(plot, &eaten.bed_id),
                ),
                bed_id: Some(eaten.bed_id.clone()),
            };
        }
    }

    if let Some(thirsty) = worst_harvested(outcomes, |outcome| outcome.drought_penalty) {
        if thirsty.drought_penalty > 0.1 {
            return Advice {
                id: "thirsty".to_owned(),
                // the two totals can't stand alone: a year with more rain than demand reads as a
                // contradiction, because the shortfall is in the daily balance between rains, where
                // the root zone holds only so much of a downpour and dries out before the next one
                text: format!(
                    "{} ran short of water in the dry spells between rains. Over the year {} mm ({} in) of rain fell against {} mm ({} in) of evaporative demand. The soil holds only so much of a downpour, so the bed dried out between rains. Water it, or move it under the panels, which cut that demand.",
                    bed_label(plot, &thirsty.bed_id),
                    js_number(math_round(year.rainfall_mm)),
                    inches(year.rainfall_mm),
                    js_number(math_round(year.reference_et_mm)),
                    inches(year.reference_et_mm),
                ),
                bed_id: Some(thirsty.bed_id.clone()),
            };
        }
    }

    let harvested = of(OutcomeKind::Harvested).len();
    let energy = energy_kwh.map_or(String::new(), |kwh| {
        format!(" The panels made {}.", approx_kwh(kwh))
    });
    Advice {
        id: "status".to_owned(),
        // the harvest share averages over every planting planned, the ones that grew nothing
        // included, so the count is named here too
        text: format!(
            "{} of {} plantings harvested in {}, averaging {} of full yield across all {}.{}",
            harvested,
            outcomes.len(),
            year.label,
            approx_percent(harvest_index.unwrap_or(0.0)),
            outcomes.len(),
            energy,
        ),
        bed_id: None,
    }
}
