//! What already surrounds a space, from `src/recommend/surroundings.ts`: the share of the sky's
//! light it takes before any panel does, the answer that share reads, the bed light dimmed by it
//! and the sentence the light step prints beside the figures (Decision Records 25 and 26)

use serde::{Deserialize, Serialize};

use crate::cited::{unsourced_claim, Cited};
use crate::clock::math_round;
use crate::text::{js_number, percent};
use crate::types::{BedLight, BedLightAtHeight, Obstruction};

/// The three answers to "What is already around the space?", from `src/types/onboarding.ts`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SiteExposure {
    Open,
    PartlySheltered,
    Overshadowed,
}

/// `SURROUNDINGS_SHADE`: how much of the sky's light the things already around a space take before
/// any panel does, as a share of the open-sky figure, per answer.
///
/// One table for two readers. The layout search spends what is left of a crop's shade budget on
/// panels, scaling the budget by one minus this share, and every bed's light is dimmed by the same
/// share before the crop ranking reads it (`shaded_by_surroundings`). Without the second, a grower
/// who said the space was in shade most of the day would get the same crop list as one with open
/// sky, because the light bake holds only the houses and trees that are drawn.
///
/// The shares are this app's own reading of the three answers, declared unsourced by
/// `surroundings_claim` so they show on the sources step: three tenths of the day's light for a
/// space shaded in the morning or the evening, and three fifths for one something tall stands over
/// for most of the day. They stand in for shade that is never uniform in a real yard, which is what
/// a three-answer question can carry and no more. Drawing the house is the upgrade
pub const fn surroundings_shade(exposure: SiteExposure) -> f64 {
    match exposure {
        SiteExposure::Open => 0.0,
        SiteExposure::PartlySheltered => 0.3,
        SiteExposure::Overshadowed => 0.6,
    }
}

/// The table `surroundings_claim` holds, keyed by answer as `SURROUNDINGS_SHADE` is
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SurroundingsShadeFigures {
    pub open: f64,
    pub partly_sheltered: f64,
    pub overshadowed: f64,
}

/// `SURROUNDINGS_CLAIM`, its justification word for word. A figure the grower types stands in for
/// the three cards (`surroundings_share`), and the claim stays with the cards: their shares are
/// this app's, and a typed figure is the grower's own
pub fn surroundings_claim() -> Cited<SurroundingsShadeFigures> {
    unsourced_claim(
        SurroundingsShadeFigures {
            open: surroundings_shade(SiteExposure::Open),
            partly_sheltered: surroundings_shade(SiteExposure::PartlySheltered),
            overshadowed: surroundings_shade(SiteExposure::Overshadowed),
        },
        "The share of open-sky light taken by what already surrounds a space (0 for open sky, 0.3 for a space shaded part of the day, 0.6 for one in shade most of the day) is a design choice of this app: the question offers three answers and no source tabulates a light share for any of them",
        None,
    )
}

/// The two answers to what is already around the space: a card, and a figure that overrides it.
/// The TypeScript picks these two fields out of `OnboardingAnswers`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurroundingsAnswers {
    pub exposure: SiteExposure,
    /// The share of the open-sky light the surroundings take, in percent, as the grower typed it,
    /// or `None` while the card stands
    pub surroundings_shade_percent: Option<f64>,
}

/// The share the grower's answer takes: their typed figure over 100, held to 0 to 1, when they
/// typed one, or the card's share
pub fn surroundings_share(answers: &SurroundingsAnswers) -> f64 {
    match answers.surroundings_shade_percent {
        None => surroundings_shade(answers.exposure),
        Some(percent) => (percent / 100.0).clamp(0.0, 1.0),
    }
}

/// Which answers the share reads: the grower's own, card or figure, unless something is drawn. A
/// drawn house or tree is the answer to what is already around the space, so the answers stand only
/// while nothing is drawn (Decision Record 26). With one drawn they read as open sky and no figure,
/// which is what the layout search is handed. The TypeScript carries any other field of the
/// answers through, and here the two answers are all there is
pub fn answers_in_force(
    obstructions: &[Obstruction],
    answers: &SurroundingsAnswers,
) -> SurroundingsAnswers {
    if obstructions.is_empty() {
        *answers
    } else {
        SurroundingsAnswers {
            exposure: SiteExposure::Open,
            surroundings_shade_percent: None,
        }
    }
}

/// The share the answers in force take: 0 while anything is drawn, the grower's share otherwise
pub fn surroundings_in_force(obstructions: &[Obstruction], answers: &SurroundingsAnswers) -> f64 {
    surroundings_share(&answers_in_force(obstructions, answers))
}

/// A bed's light with the surroundings' share taken off it.
///
/// The under-array figures, each plane's mean among them, are dimmed and the open-sky reference is
/// left alone, so the dimmed figures carry the compounded shade: a bed the panels shade by a fifth
/// in a space that already loses three tenths reads as shaded by 1 - 0.8 x 0.7, which is the shade
/// the plant stands in. `monthly_baked_mean_dli_mol_m2_day` stays as the bake left it, the panels
/// and anything drawn, on the ground and on every plane, so the design ceiling reads that share on
/// its own. A share of 0 gives back a copy equal to the light it was handed, where the TypeScript
/// hands back the same object
pub fn shaded_by_surroundings(light: &BedLight, share: f64) -> BedLight {
    if share == 0.0 {
        return light.clone();
    }
    let keep = 1.0 - share;
    BedLight {
        monthly_mean_dli_mol_m2_day: light.monthly_mean_dli_mol_m2_day.map(|value| value * keep),
        monthly_min_dli_mol_m2_day: light.monthly_min_dli_mol_m2_day.map(|value| value * keep),
        monthly_rsr: light.monthly_rsr.map(|rsr| 1.0 - (1.0 - rsr) * keep),
        annual_mean_dli_mol_m2_day: light.annual_mean_dli_mol_m2_day * keep,
        at_heights: light
            .at_heights
            .iter()
            .map(|plane| BedLightAtHeight {
                monthly_mean_dli_mol_m2_day: plane
                    .monthly_mean_dli_mol_m2_day
                    .map(|value| value * keep),
                ..plane.clone()
            })
            .collect(),
        ..light.clone()
    }
}

/// "a house" for one, "2 houses" for more
fn count_word(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("a {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// What is drawn, read out: a house, a tree, or both, however many of each. "a house", "a tree",
/// "a house and a tree", "2 houses", "2 houses and a tree" (Decision Record 26), and an empty
/// phrase with nothing drawn
pub fn drawn_phrase(obstructions: &[Obstruction]) -> String {
    let houses = obstructions
        .iter()
        .filter(|obstruction| matches!(obstruction, Obstruction::House { .. }))
        .count();
    let trees = obstructions
        .iter()
        .filter(|obstruction| matches!(obstruction, Obstruction::Tree { .. }))
        .count();
    let mut parts: Vec<String> = Vec::new();
    if houses > 0 {
        parts.push(count_word(houses, "house", "houses"));
    }
    if trees > 0 {
        parts.push(count_word(trees, "tree", "trees"));
    }
    parts.join(" and ")
}

/// `phrase.charAt(0).toUpperCase() + phrase.slice(1)`, for a phrase that starts with a letter or a
/// digit
fn capitalized(phrase: &str) -> String {
    let mut chars = phrase.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The sentence the light step prints beside the figures, or `None` where the answer took nothing
/// off. While something is drawn it names what is drawn, since the drawing answers the surroundings
/// question then. Otherwise it says what the grower's answer took off the figures: their typed
/// figure as they typed it, rounded to a whole percent, or the card's share.
///
/// It leads with `drawn_phrase` capitalized, because the phrase carries its own article or count,
/// and "The" in front of it would double the determiner ("The a house you drew")
pub fn surroundings_note(
    answers: &SurroundingsAnswers,
    obstructions: &[Obstruction],
) -> Option<String> {
    if !obstructions.is_empty() {
        let phrase = capitalized(&drawn_phrase(obstructions));
        let shades = if obstructions.len() == 1 {
            "shades"
        } else {
            "shade"
        };
        return Some(format!(
            "{phrase} you drew {shades} every figure here and the map on the ground. Your answer to what is around the space isn't applied while a house or a tree is drawn."
        ));
    }
    let share = surroundings_share(answers);
    if share == 0.0 {
        return None;
    }
    if let Some(percent) = answers.surroundings_shade_percent {
        let typed = js_number(math_round(percent));
        return Some(format!(
            "Your figure of {typed}% shade takes {typed}% off every figure here before the panels do. The map on the ground shows the panels' shade alone."
        ));
    }
    let taken = percent(share);
    let answer = if answers.exposure == SiteExposure::Overshadowed {
        "in shade most of the day"
    } else {
        "shaded for part of the day"
    };
    Some(format!(
        "Your answer that the space is {answer} takes about {taken} off every figure here before the panels do. The map on the ground shows the panels' shade alone."
    ))
}
