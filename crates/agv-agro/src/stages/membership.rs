//! ECOCROP's membership functions, from `src/recommend/membership.ts`: the trapezoid a crop's
//! temperature and rainfall are scored on, the ramp its season length is scored on and the coarse
//! Köppen check. Liebig's law of the minimum combines them, so the score names the parameter that
//! limits the crop (Decision Record 10).
//!
//! The arithmetic is the TypeScript's in its order, and every comparison is the one it writes, so
//! a value on a boundary lands on the same side in both

use serde::{Deserialize, Serialize};

use crate::types::{EcocropEnvelope, EcocropParameter, Trapezoid};

/// One membership per ECOCROP parameter, the TypeScript's `Record<EcocropParameter, Fraction>`,
/// keyed in the JSON by each parameter's own spelling
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ByParameter {
    pub temperature: f64,
    pub rainfall: f64,
    #[serde(rename = "cycle-length")]
    pub cycle_length: f64,
    pub koppen: f64,
}

impl ByParameter {
    /// The membership for `parameter`, as `byParameter[parameter]` reads it
    pub fn at(&self, parameter: EcocropParameter) -> f64 {
        match parameter {
            EcocropParameter::Temperature => self.temperature,
            EcocropParameter::Rainfall => self.rainfall,
            EcocropParameter::CycleLength => self.cycle_length,
            EcocropParameter::Koppen => self.koppen,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MembershipScore {
    /// The lowest of the four memberships
    pub overall: f64,
    pub by_parameter: ByParameter,
    /// The parameter `overall` came from, the first of `ECOCROP_PARAMETERS` where two tie
    pub limiting_parameter: EcocropParameter,
}

/// The order the limiting parameter is searched in, which decides a tie
pub const ECOCROP_PARAMETERS: [EcocropParameter; 4] = [
    EcocropParameter::Temperature,
    EcocropParameter::Rainfall,
    EcocropParameter::CycleLength,
    EcocropParameter::Koppen,
];

/// The classic ECOCROP piecewise-linear trapezoid: 0 at and beyond the absolute bounds, 1 across
/// the optimum plateau and a straight ramp on each shoulder. A shoulder of zero width reads as
/// part of the plateau
pub fn trapezoid_membership(value: f64, shape: &Trapezoid) -> f64 {
    if value <= shape.absolute_min || value >= shape.absolute_max {
        return 0.0;
    }
    if (shape.optimum_min..=shape.optimum_max).contains(&value) {
        return 1.0;
    }
    if value < shape.optimum_min {
        let span = shape.optimum_min - shape.absolute_min;
        return if span <= 0.0 {
            1.0
        } else {
            (value - shape.absolute_min) / span
        };
    }
    let span = shape.absolute_max - shape.optimum_max;
    if span <= 0.0 {
        1.0
    } else {
        (shape.absolute_max - value) / span
    }
}

/// What a season of exactly GMIN days scores. A season longer than GMAX is never a problem for a
/// garden crop, so the cycle parameter rises as a ramp with no falling side, where a symmetric
/// trapezoid would add one. Clearing GMIN is feasibility, and comfortably exceeding GMAX is a good
/// fit
pub const CYCLE_MEMBERSHIP_AT_GMIN: f64 = 0.8;

/// The season length against the crop's cycle: 0 at or below seven tenths of GMIN,
/// `CYCLE_MEMBERSHIP_AT_GMIN` at GMIN and 1 from GMAX on, straight lines between
pub fn cycle_length_membership(season_length_days: f64, min_days: f64, max_days: f64) -> f64 {
    if season_length_days >= max_days {
        return 1.0;
    }
    if season_length_days >= min_days {
        let span = max_days - min_days;
        let above = if span <= 0.0 {
            1.0
        } else {
            (season_length_days - min_days) / span
        };
        return CYCLE_MEMBERSHIP_AT_GMIN + above * (1.0 - CYCLE_MEMBERSHIP_AT_GMIN);
    }
    let floor = min_days * 0.7;
    if season_length_days <= floor {
        return 0.0;
    }
    ((season_length_days - floor) / (min_days - floor)) * CYCLE_MEMBERSHIP_AT_GMIN
}

/// Köppen is a coarse plausibility check, so a mismatch lowers the score and never zeroes it: a
/// code sharing its main class, the first letter, with an allowed code keeps 0.85 and any other
/// keeps 0.7. An empty list means the crop is unrestricted
pub fn koppen_membership(observed: &str, allowed: &[String]) -> f64 {
    if allowed.is_empty() {
        return 1.0;
    }
    if allowed.iter().any(|code| code == observed) {
        return 1.0;
    }
    // `observed.slice(0, 1)`: the first character. JavaScript takes one UTF-16 unit and this takes
    // one whole character, which differ only past the Basic Multilingual Plane, where no Köppen
    // code reaches. An empty code gives an empty class, which every code starts with, in both
    let main_class = &observed[..observed.chars().next().map_or(0, char::len_utf8)];
    if allowed.iter().any(|code| code.starts_with(main_class)) {
        0.85
    } else {
        0.7
    }
}

/// What the site offers a crop, in the units its ECOCROP envelope is written in
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EcocropObservation {
    pub mean_temp_c: f64,
    pub annual_rainfall_mm: f64,
    pub season_length_days: f64,
    pub koppen_code: String,
}

/// Liebig's law of the minimum across the parameters, which hands back the limiting one for free.
/// The scan keeps the first minimum, since only a strictly lower value replaces it. Rainfall reads 1
/// on an irrigated bed, because ECOCROP's RMIN and RMAX are calibrated for rain-fed field
/// agriculture. Soil pH is left out: it's a fact about a bed, and `soil_water_stage` scores it
/// against the bed's own soil (Decision Record 10)
pub fn ecocrop_membership(
    envelope: &EcocropEnvelope,
    observed: &EcocropObservation,
    irrigation_available: bool,
) -> MembershipScore {
    let by_parameter = ByParameter {
        temperature: trapezoid_membership(observed.mean_temp_c, &envelope.temperature_c),
        rainfall: if irrigation_available {
            1.0
        } else {
            trapezoid_membership(observed.annual_rainfall_mm, &envelope.annual_rainfall_mm)
        },
        cycle_length: cycle_length_membership(
            observed.season_length_days,
            envelope.cycle_length_days.min,
            envelope.cycle_length_days.max,
        ),
        koppen: koppen_membership(&observed.koppen_code, &envelope.koppen_codes),
    };

    let mut limiting_parameter = EcocropParameter::Temperature;
    let mut overall = f64::INFINITY;
    for parameter in ECOCROP_PARAMETERS {
        let value = by_parameter.at(parameter);
        if value < overall {
            overall = value;
            limiting_parameter = parameter;
        }
    }
    MembershipScore {
        overall,
        by_parameter,
        limiting_parameter,
    }
}
