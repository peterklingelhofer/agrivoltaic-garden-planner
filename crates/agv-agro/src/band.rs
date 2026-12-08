//! A figure as an interval, with the confidence it's stated at and the terms that set its width,
//! ported from `src/types/band.ts`.
//!
//! Decision Record 7 has every yield render with its band and name the term that moves the band
//! most, so the attribution travels inside the band and no renderer has to rebuild it

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where a band's width comes from.
///
/// `MountStructure` and `Crowding` are the members that aren't about light, weather or ground. A
/// build cost spans NREL's three crop-mount structures, and which of the three a garden array is,
/// is the whole width of that band. None of the five physical sources describes it, and borrowing
/// one would have labeled a dollar figure as dominated by soil water.
///
/// `Crowding` is this app's own spacing penalty on a yield band, named so the share it takes is
/// never read as part of the published crop response it's applied to.
///
/// `FullSunYield` is the spread of a crop's published full-sun yields, lowest to highest, which a
/// kilogram band takes on when the relative band is scaled by it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UncertaintySource {
    CropResponse,
    SeasonalPar,
    OpticalGeometry,
    WeatherTmy,
    SoilWater,
    MountStructure,
    Crowding,
    FullSunYield,
}

/// What the endpoints mean. Carried as data so no renderer ever has to name the interval type in a
/// hardcoded string, which is how a confidence interval gets mislabeled as a prediction interval
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntervalKind {
    Confidence,
    Prediction,
    Tolerance,
    Range,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UncertaintyContribution {
    pub source: UncertaintySource,
    pub half_width_fraction: f64,
    pub note: String,
}

/// Built by `interval`, which puts the smaller end first whichever order it's given
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Banded {
    pub interval: Interval,
    /// 0.5, 0.68, 0.8, 0.9 or 0.95, the levels the TypeScript's `ConfidenceLevel` allows
    pub confidence: f64,
    pub interval_kind: IntervalKind,
    pub dominant_source: UncertaintySource,
    pub contributions: Vec<UncertaintyContribution>,
}

pub fn interval(a: f64, b: f64) -> Interval {
    Interval {
        lower: a.min(b),
        upper: a.max(b),
    }
}

pub fn banded(
    bounds: Interval,
    confidence: f64,
    interval_kind: IntervalKind,
    dominant_source: UncertaintySource,
    contributions: Vec<UncertaintyContribution>,
) -> Banded {
    Banded {
        interval: bounds,
        confidence,
        interval_kind,
        dominant_source,
        contributions,
    }
}

pub fn band_half_width(value: &Banded) -> f64 {
    (value.interval.upper - value.interval.lower) / 2.0
}

/// The band collapsed to one number, for code that has to order candidates or apply a single
/// multiplier. Decision Record 7 keeps every displayed yield a band, which is why the TypeScript
/// names this `unsafeBandMidpoint` and `src/ui/point-estimate.test.ts` pins the modules allowed
/// to call it
pub fn band_midpoint(value: &Banded) -> f64 {
    (value.interval.lower + value.interval.upper) / 2.0
}

/// One more term spread over the band, listed after the others so the renderer names it. The
/// dominant source stays as it was
pub fn widen_band(value: &Banded, extra: UncertaintyContribution) -> Banded {
    let bounds = interval(
        value.interval.lower * (1.0 - extra.half_width_fraction),
        value.interval.upper * (1.0 + extra.half_width_fraction),
    );
    let mut contributions = value.contributions.clone();
    contributions.push(extra);
    banded(
        bounds,
        value.confidence,
        value.interval_kind,
        value.dominant_source,
        contributions,
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LandEquivalentRatio {
    pub total_ler: Banded,
    /// A `Map` in TypeScript, where insertion orders the keys. A `BTreeMap` writes them sorted
    pub partial_ler_by_crop_id: BTreeMap<String, Banded>,
    /// The electricity partial, kept separate so the total can be read as crops plus power
    pub electricity: Banded,
}
