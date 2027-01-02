//! Season-cumulative shade to a banded relative yield, ported from `src/recommend/yield.ts` and
//! renamed because `yield` is a reserved word in Rust.
//!
//! Decision Record 7 sets the shape: every yield is a band, the crop group's 95% confidence
//! interval with the seasonal PAR allowance spread over it and crowding taken off both ends, and
//! the term that moves it most is named. Decision Record 6 sets the gate: a shade-driven gain above
//! full yield is withheld unless the site is water-limited

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::band::{
    banded, interval, Banded, Interval, IntervalKind, LandEquivalentRatio, UncertaintyContribution,
    UncertaintySource,
};
use crate::cited::{unsourced_claim, Cited, DataTier};
use crate::laub::{LaubAnchor, LaubCropGroup, LaubCurve};

pub const SEASONAL_PAR_HALF_WIDTH: f64 = 0.1;

/// The allowance is this app's own, from Decision Record 7's one line. Declared so it reaches the
/// sources step's ledger beside the crowding penalty it sits next to in every band (Decision
/// Record 23)
pub fn seasonal_par_claim() -> Cited<f64> {
    unsourced_claim(
        SEASONAL_PAR_HALF_WIDTH,
        "The plus or minus 10 percent on a season’s total PAR (the light plants use) is this app’s own figure. No cited source gives an uncertainty for a season’s total light. The relative yield it widens is a ratio of two light totals from the same weather series",
        None,
    )
}

pub fn seasonal_par_contribution() -> UncertaintyContribution {
    UncertaintyContribution {
        source: UncertaintySource::SeasonalPar,
        half_width_fraction: SEASONAL_PAR_HALF_WIDTH,
        note: String::new(),
    }
}

/// `laub_relative_yield` replaces the half width with the curve's own and appends the group to
/// the note
pub fn crop_response_contribution() -> UncertaintyContribution {
    UncertaintyContribution {
        source: UncertaintySource::CropResponse,
        half_width_fraction: 0.3,
        note: "The crop group's 95 percent confidence interval, from Laub et al. 2022 Table S2. Prediction intervals are drawn in the paper’s Fig. 3 and aren't tabulated, so this band is the confidence interval".to_owned(),
    }
}

/// The crowding term is a shift: both ends of the band are scaled down by the penalty, so its
/// `half_width_fraction` carries the share it takes, and the renderer prints that share as the
/// reduction it is. The figure it scales is `MAX_CROWDING_YIELD_PENALTY`, declared unsourced in
/// the ledger
pub fn crowding_contribution() -> UncertaintyContribution {
    UncertaintyContribution {
        source: UncertaintySource::Crowding,
        half_width_fraction: 0.0,
        note: "The share of the crop-response yield that crowding at catalog spacing takes off both ends of the band. It has no source, and the sources step lists it as a gap".to_owned(),
    }
}

/// Keeps a zero out of `log10`. The smallest published bound is 0.044, so no table value ever
/// meets the floor
const LOG_FLOOR: f64 = 1e-4;

fn to_log(value: f64) -> f64 {
    value.max(LOG_FLOOR).log10()
}

fn from_log(value: f64) -> f64 {
    10f64.powf(value)
}

/// The published confidence bounds are symmetric on the log10 scale, so every interpolation
/// between anchors happens in log space (Decision Record 7)
fn interpolate_log(a: f64, b: f64, t: f64) -> f64 {
    from_log(to_log(a) + (to_log(b) - to_log(a)) * t)
}

/// Full yield at no shade, where every curve starts because the regression is forced through the
/// origin (Decision Record 6)
const ORIGIN: LaubAnchor = LaubAnchor {
    rsr: 0.0,
    relative_yield: 1.0,
    ci_low: 1.0,
    ci_high: 1.0,
};

/// The prediction and its two confidence bounds at one shade level
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Interpolated {
    pub value: f64,
    pub low: f64,
    pub high: f64,
}

/// Log-linear between neighboring anchors, starting from full yield at no shade, and held at the
/// last anchor past it, because Table S2 stops at 90% RSR
pub fn interpolate_laub_anchors(anchors: &[LaubAnchor], rsr: f64) -> Interpolated {
    let last = anchors.last().unwrap_or(&ORIGIN);
    let held = Interpolated {
        value: last.relative_yield,
        low: last.ci_low,
        high: last.ci_high,
    };
    if rsr >= last.rsr {
        return held;
    }
    for (previous, current) in std::iter::once(&ORIGIN).chain(anchors).zip(anchors) {
        if rsr <= current.rsr {
            let span = current.rsr - previous.rsr;
            let t = if span <= 0.0 {
                0.0
            } else {
                (rsr - previous.rsr) / span
            };
            return Interpolated {
                value: interpolate_log(previous.relative_yield, current.relative_yield, t),
                low: interpolate_log(previous.ci_low, current.ci_low, t),
                high: interpolate_log(previous.ci_high, current.ci_high, t),
            };
        }
    }
    held
}

/// Season-cumulative RSR to a banded relative yield through the crop group's own Laub et al. 2022
/// curve. Never a scalar, and this band alone is the crop-response term (Decision Record 7).
/// `estimate_yield` adds the other terms and names whichever moves the band most
pub fn laub_relative_yield(curve: &LaubCurve, rsr: f64, water_limited: bool) -> Banded {
    let raw = interpolate_laub_anchors(curve.anchors.value(), rsr);
    // any "shade improves yield" pathway is gated on the water-limitation flag
    let cap = if water_limited { f64::INFINITY } else { 1.0 };
    let lower = raw.low.min(cap);
    let upper = raw.high.min(cap);
    let template = crop_response_contribution();
    let note = format!(
        "{}. Crop group {}, n={} studies",
        template.note,
        curve.group.as_str(),
        curve.study_count
    );
    banded(
        interval(lower, upper),
        0.95,
        IntervalKind::Confidence,
        UncertaintySource::CropResponse,
        vec![UncertaintyContribution {
            half_width_fraction: (upper - lower).max(0.0) / 2.0,
            note,
            ..template
        }],
    )
}

/// The curve's own prediction, gated as the band is
pub fn laub_central_relative_yield(curve: &LaubCurve, rsr: f64, water_limited: bool) -> f64 {
    let raw = interpolate_laub_anchors(curve.anchors.value(), rsr);
    if water_limited {
        raw.value
    } else {
        raw.value.min(1.0)
    }
}

/// Groups with two to four studies carry a far weaker evidence base
pub const WEAK_EVIDENCE_STUDY_COUNT: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum YieldCaveatCode {
    /// The DLI threshold's own evidence tier is inferred and unmeasured: a claim about the light
    /// gate, distinct from `WeakEvidenceBase`, which is a claim about the Laub relative-yield
    /// curve. One shared code would collide whenever a crop is both, which would duplicate a React
    /// list key
    TierCInference,
    /// A whole month of the crop's season above its tipburn figure, raised by the light gate and
    /// holding nothing back
    TipburnNote,
    ProxyShadeCloth,
    /// The berry, fruit and fruity vegetable curves, whose trials mostly weighed fresh fruit (Laub
    /// et al. 2022, p. 8)
    FreshWeightBasis,
    /// The crop's Laub group is an analogy: an excluded species, a different harvested organ, or a
    /// family no group holds. Carried per crop from the catalog row
    GroupIsAProxy,
    WaterLimitationGated,
    PaywalledSource,
    WeakEvidenceBase,
    /// The kilogram band's full-sun yield: the tier of its sources and how many there are
    FullSunYieldSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YieldCaveat {
    pub code: YieldCaveatCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YieldEstimate {
    pub crop_id: String,
    pub bed_id: String,
    pub laub_group: LaubCropGroup,
    pub season_cumulative_rsr: f64,
    pub relative_yield: Banded,
    /// The relative band times the crop's full-sun yield, lower by lower and upper by upper. The
    /// Laub curves give yield relative to the same crop unshaded, so this is `None` for a crop with
    /// no full-sun yield on record to scale
    pub absolute_yield_kg_per_m2_season: Option<Banded>,
    pub water_limited: bool,
    pub caveats: Vec<YieldCaveat>,
}

/// A spread as a share of its own size: the half-width over the midpoint
fn relative_half_width(bounds: &Interval) -> f64 {
    let sum = bounds.upper + bounds.lower;
    if sum > 0.0 {
        (bounds.upper - bounds.lower).max(0.0) / sum
    } else {
        0.0
    }
}

/// "Tier B", the tier a cited figure states, for a sentence
fn tier_words(full_sun: &Cited<Interval>) -> &'static str {
    match full_sun.tier() {
        Some(DataTier::A) => "Tier A",
        Some(DataTier::B) => "Tier B",
        Some(DataTier::C) => "Tier C",
        None => "unsourced",
    }
}

/// The relative band times the full-sun yield, lower by lower and upper by upper, as a range. Its
/// terms are the relative band's and the spread of the full-sun figures, and the term named is the
/// one with the largest half-width fraction, the relative band's first on a tie
fn absolute_yield(relative: &Banded, full_sun: &Cited<Interval>) -> Banded {
    let bounds = full_sun.value();
    let count = full_sun.citations().len();
    let mut contributions = relative.contributions.clone();
    contributions.push(UncertaintyContribution {
        source: UncertaintySource::FullSunYield,
        half_width_fraction: relative_half_width(bounds),
        note: format!(
            "The spread of the crop's published full-sun yields, lowest to highest, from {count} {} source{}",
            tier_words(full_sun),
            if count == 1 { "" } else { "s" },
        ),
    });
    let mut dominant = relative.dominant_source;
    let mut widest = f64::NEG_INFINITY;
    for term in &contributions {
        if term.half_width_fraction > widest {
            widest = term.half_width_fraction;
            dominant = term.source;
        }
    }
    banded(
        interval(
            relative.interval.lower * bounds.lower,
            relative.interval.upper * bounds.upper,
        ),
        relative.confidence,
        IntervalKind::Range,
        dominant,
        contributions,
    )
}

/// The caller's `caveats` come first, then the ones the curve raises, then the full-sun yield's.
/// Eight arguments: the TypeScript's seven, which a call reads term for term against, and the
/// crop's full-sun yield, which each caller reads off the crop it holds
#[allow(clippy::too_many_arguments)]
pub fn estimate_yield(
    crop_id: &str,
    bed_id: &str,
    curve: &LaubCurve,
    rsr: f64,
    crowding_penalty: f64,
    water_limited: bool,
    caveats: &[YieldCaveat],
    full_sun: Option<&Cited<Interval>>,
) -> YieldEstimate {
    let base = laub_relative_yield(curve, rsr, water_limited);
    let retained = 1.0 - crowding_penalty;
    // the gain above full yield stays withheld after the PAR allowance too, or a planting at 1%
    // shade would read 110% beside the caveat that says the gain is withheld
    let cap = if water_limited { f64::INFINITY } else { 1.0 };
    let lower = (base.interval.lower * retained * (1.0 - SEASONAL_PAR_HALF_WIDTH)).min(cap);
    let upper = (base.interval.upper * retained * (1.0 + SEASONAL_PAR_HALF_WIDTH)).min(cap);
    // which term moves the band most, in absolute yield, so the attribution follows the numbers:
    // half the published interval, the PAR allowance either side of its midpoint, and the whole
    // crowding shift. Ties go to the crop response, then to PAR, so an unshaded and uncrowded bed
    // reads as the PAR allowance it is
    let mid = (base.interval.lower + base.interval.upper) / 2.0;
    let widths = [
        (
            UncertaintySource::CropResponse,
            (base.interval.upper - base.interval.lower) / 2.0,
        ),
        (
            UncertaintySource::SeasonalPar,
            SEASONAL_PAR_HALF_WIDTH * mid,
        ),
        (UncertaintySource::Crowding, crowding_penalty * mid),
    ];
    let mut dominant = widths[0];
    for entry in &widths[1..] {
        if entry.1 > dominant.1 {
            dominant = *entry;
        }
    }
    let mut contributions = base.contributions;
    contributions.push(seasonal_par_contribution());
    contributions.push(UncertaintyContribution {
        half_width_fraction: crowding_penalty,
        ..crowding_contribution()
    });
    let relative_yield = banded(
        interval(lower, upper),
        base.confidence,
        base.interval_kind,
        dominant.0,
        contributions,
    );

    let raw = interpolate_laub_anchors(curve.anchors.value(), rsr);
    let mut all = caveats.to_vec();
    if !water_limited && raw.value > 1.0 {
        all.push(YieldCaveat {
            code: YieldCaveatCode::WaterLimitationGated,
            message: "The curve predicts a yield gain at this shade level. Its authors say a gain needs indirect benefits of shade, such as lower water loss, and this site isn't water-limited, so the gain is withheld".to_owned(),
        });
    }
    if curve.study_count <= WEAK_EVIDENCE_STUDY_COUNT {
        // named apart from the pipeline's own 'tier-c-inference' caveat (crop.light.dliMinMolM2Day
        // tier C) because the two are different claims that happen to both be about a thin
        // evidence base: this one is about the Laub relative-yield curve, that one is about the
        // DLI threshold. Sharing one code would collide whenever a crop triggered both,
        // duplicating a React list key
        all.push(YieldCaveat {
            code: YieldCaveatCode::WeakEvidenceBase,
            message: format!(
                "The {} curve rests on only {} studies, among the thinnest evidence bases of the nine groups",
                curve.group.as_str(),
                curve.study_count
            ),
        });
    }
    all.push(YieldCaveat {
        code: YieldCaveatCode::ProxyShadeCloth,
        message: "The meta-analysis found no significant difference between kinds of shade, though only two of its studies tested more than one at the same site. Shade-cloth trials are pooled with panel trials".to_owned(),
    });
    if matches!(
        curve.group,
        LaubCropGroup::Berries | LaubCropGroup::Fruits | LaubCropGroup::FruityVegetables
    ) {
        all.push(YieldCaveat {
            code: YieldCaveatCode::FreshWeightBasis,
            message: "The trials behind this curve mostly weighed fresh fruit. Shaded fruit can hold more water, so its dry weight can fall further than this shows".to_owned(),
        });
    }
    if let Some(note) = &curve.group_note {
        all.push(YieldCaveat {
            code: YieldCaveatCode::GroupIsAProxy,
            message: note.clone(),
        });
    }
    if let Some(full_sun) = full_sun {
        // the works behind the figures, which a source of several figures counts once
        let count = full_sun.citations().len();
        all.push(YieldCaveat {
            code: YieldCaveatCode::FullSunYieldSource,
            message: format!(
                "Full-sun yield from {count} {} {}, converted by the spacing or the area {} gives",
                tier_words(full_sun),
                if count == 1 { "source" } else { "sources" },
                if count == 1 { "it" } else { "each" },
            ),
        });
    }

    YieldEstimate {
        crop_id: crop_id.to_owned(),
        bed_id: bed_id.to_owned(),
        laub_group: curve.group,
        season_cumulative_rsr: rsr,
        absolute_yield_kg_per_m2_season: full_sun
            .map(|full_sun| absolute_yield(&relative_yield, full_sun)),
        relative_yield,
        water_limited,
        caveats: all,
    }
}

/// A land equivalent ratio's total and electricity term as bare intervals, all that a caller
/// ranking combinations by the ratio reads
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LerIntervals {
    pub total_ler: Interval,
    pub electricity: Interval,
}

/// The ratio's two intervals, summed here for the full ratio and the lean one alike. The total
/// starts at the electricity bounds and adds each crop band's bounds in the order given, one bed at
/// a time, so a crop in several beds adds each bed in turn. A floating-point sum depends on its
/// order, and one order for both is what makes the two answers agree to the bit
fn ratio_intervals(energy: Interval, bands: impl Iterator<Item = Interval>) -> LerIntervals {
    let mut lower = energy.lower;
    let mut upper = energy.upper;
    for band in bands {
        lower += band.lower;
        upper += band.upper;
    }
    LerIntervals {
        total_ler: interval(lower, upper),
        electricity: interval(energy.lower, energy.upper),
    }
}

/// Agrivoltaic LER after Dupraz et al. 2011: the crop partial ratios plus the electricity term. A
/// total above 1 means the shared land as a whole out-produces the sole uses.
///
/// Every partial names its own denominator. Crops are measured against the same crop unshaded on
/// the same land, which is what the Laub curve returns at RSR 0. Electricity is measured against
/// the sole-use PV plant stated verbatim by `REFERENCE_DEFINITION` in `src/sim/pv/ler.ts`, and
/// that definition travels with the report because the ratio is meaningless without it
pub fn land_equivalent_ratio(
    estimates: &[YieldEstimate],
    energy_ratio: &Banded,
) -> LandEquivalentRatio {
    let intervals = ratio_intervals(
        energy_ratio.interval,
        estimates
            .iter()
            .map(|estimate| estimate.relative_yield.interval),
    );
    let mut partial_ler_by_crop_id: BTreeMap<String, Banded> = BTreeMap::new();
    let mut contributions = energy_ratio.contributions.clone();
    for estimate in estimates {
        let band = &estimate.relative_yield;
        // a species grown in several beds contributes one partial ratio for the plot
        let existing = partial_ler_by_crop_id.get(&estimate.crop_id);
        let mut partial_contributions = existing
            .map(|partial| partial.contributions.clone())
            .unwrap_or_default();
        partial_contributions.extend(band.contributions.iter().cloned());
        let partial = banded(
            interval(
                existing.map_or(0.0, |partial| partial.interval.lower) + band.interval.lower,
                existing.map_or(0.0, |partial| partial.interval.upper) + band.interval.upper,
            ),
            band.confidence,
            band.interval_kind,
            UncertaintySource::CropResponse,
            partial_contributions,
        );
        partial_ler_by_crop_id.insert(estimate.crop_id.clone(), partial);
        contributions.extend(band.contributions.iter().cloned());
    }
    LandEquivalentRatio {
        total_ler: banded(
            intervals.total_ler,
            0.95,
            IntervalKind::Confidence,
            UncertaintySource::CropResponse,
            contributions,
        ),
        partial_ler_by_crop_id,
        electricity: banded(
            intervals.electricity,
            energy_ratio.confidence,
            energy_ratio.interval_kind,
            energy_ratio.dominant_source,
            energy_ratio.contributions.clone(),
        ),
    }
}

/// `land_equivalent_ratio`'s total and electricity intervals without the bands around them, for
/// the suggester, which ranks thousands of combinations by the two and never reads a partial or a
/// term. Each partial is one bed's crop band, in the order the full ratio would take the
/// estimates. The sums are the full ratio's own, which add each bed in turn and never group by
/// crop, so no crop id is needed and a crop in two beds reads the same here as there
pub fn land_equivalent_ratio_intervals(partials: &[Interval], energy: Interval) -> LerIntervals {
    ratio_intervals(energy, partials.iter().copied())
}
