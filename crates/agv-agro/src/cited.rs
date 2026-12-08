//! A figure and the evidence behind it, the part of `src/types/cited.ts` the shade response uses.
//!
//! The planner prints a figure's provenance beside the figure, so a value crossing to the browser
//! carries its record in the shape the TypeScript reads: one flat object tagged by `provenance`,
//! with the same five provenances

use serde::{Deserialize, Serialize};

/// The strength of the evidence behind a figure, `A` the strongest, written as the bare letter.
/// A Tier C figure is this app's own and is never shown as a measurement (Decision Record 23)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataTier {
    A,
    B,
    C,
}

/// A value and what stands behind it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "provenance", rename_all = "lowercase")]
pub enum Cited<T> {
    /// Quoted from the cited work
    Verbatim {
        value: T,
        tier: DataTier,
        citations: Vec<String>,
        caveat: Option<String>,
    },
    /// Worked out from the cited work, with `derivation` saying how, so the figure is never quoted
    /// as the work's own
    Derived {
        value: T,
        tier: DataTier,
        citations: Vec<String>,
        derivation: String,
        caveat: Option<String>,
    },
    /// This app's reading of the cited work, always Tier C, with `basis` saying what it rests on.
    /// The citations are empty where no cited work prints the figure: an inference naming a work
    /// the number isn't in survives a spot check, so it's a worse record than one naming none
    Inferred {
        value: T,
        tier: DataTier,
        citations: Vec<String>,
        basis: String,
        caveat: Option<String>,
    },
    /// Computed with the model `model` names
    Computed {
        value: T,
        tier: DataTier,
        citations: Vec<String>,
        model: String,
        caveat: Option<String>,
    },
    /// This app's own figure with no peer-reviewed backing, which the interface shows as a gap
    Unsourced {
        value: T,
        /// `()` because an unsourced claim has no tier to hold, and serde writes it as the `null`
        /// the TypeScript type pins
        tier: (),
        /// Empty, as `unsourced_claim` leaves it
        citations: Vec<String>,
        justification: String,
        caveat: Option<String>,
    },
}

impl<T> Cited<T> {
    /// Every provenance holds a value, which TypeScript reads as `cited.value`
    pub fn value(&self) -> &T {
        match self {
            Cited::Verbatim { value, .. }
            | Cited::Derived { value, .. }
            | Cited::Inferred { value, .. }
            | Cited::Computed { value, .. }
            | Cited::Unsourced { value, .. } => value,
        }
    }

    /// The tier of the evidence behind the value, which TypeScript reads as `cited.tier`, and
    /// `None` for an unsourced claim, whose tier is the TypeScript's `null`
    pub fn tier(&self) -> Option<DataTier> {
        match self {
            Cited::Verbatim { tier, .. }
            | Cited::Derived { tier, .. }
            | Cited::Inferred { tier, .. }
            | Cited::Computed { tier, .. } => Some(*tier),
            Cited::Unsourced { .. } => None,
        }
    }

    /// The citation ids behind the value, which TypeScript reads as `cited.citations`. Every
    /// provenance holds the list, and `unsourced_claim` leaves an unsourced claim's empty
    pub fn citations(&self) -> &[String] {
        match self {
            Cited::Verbatim { citations, .. }
            | Cited::Derived { citations, .. }
            | Cited::Inferred { citations, .. }
            | Cited::Computed { citations, .. }
            | Cited::Unsourced { citations, .. } => citations,
        }
    }
}

pub fn cited_verbatim<T>(
    value: T,
    tier: DataTier,
    citations: &[&str],
    caveat: Option<&str>,
) -> Cited<T> {
    Cited::Verbatim {
        value,
        tier,
        citations: citations.iter().map(|id| (*id).to_owned()).collect(),
        caveat: caveat.map(str::to_owned),
    }
}

pub fn cited_derived<T>(
    value: T,
    tier: DataTier,
    citations: &[&str],
    derivation: &str,
    caveat: Option<&str>,
) -> Cited<T> {
    Cited::Derived {
        value,
        tier,
        citations: citations.iter().map(|id| (*id).to_owned()).collect(),
        derivation: derivation.to_owned(),
        caveat: caveat.map(str::to_owned),
    }
}

/// Always Tier C, as the TypeScript's `citedInferred` pins it
pub fn cited_inferred<T>(
    value: T,
    citations: &[&str],
    basis: &str,
    caveat: Option<&str>,
) -> Cited<T> {
    Cited::Inferred {
        value,
        tier: DataTier::C,
        citations: citations.iter().map(|id| (*id).to_owned()).collect(),
        basis: basis.to_owned(),
        caveat: caveat.map(str::to_owned),
    }
}

pub fn cited_computed<T>(
    value: T,
    tier: DataTier,
    citations: &[&str],
    model: &str,
    caveat: Option<&str>,
) -> Cited<T> {
    Cited::Computed {
        value,
        tier,
        citations: citations.iter().map(|id| (*id).to_owned()).collect(),
        model: model.to_owned(),
        caveat: caveat.map(str::to_owned),
    }
}

/// Every call is a greppable admission of a figure with no peer-reviewed backing, and the sources
/// step lists each one as a gap
pub fn unsourced_claim<T>(value: T, justification: &str, caveat: Option<&str>) -> Cited<T> {
    Cited::Unsourced {
        value,
        tier: (),
        citations: Vec::new(),
        justification: justification.to_owned(),
        caveat: caveat.map(str::to_owned),
    }
}
