//! How panels split the rain over a bed, and the notes that say how far to trust it

use serde::{Deserialize, Serialize};

use super::{BedRain, PanelRainSplit};
use crate::cited::{unsourced_claim, Cited};

/// Elamri et al. 2018 measured this under flat panels in one rain event
pub const RAIN_DISTRIBUTION_CV_FLAT: f64 = 2.13;
/// Elamri et al. 2018 measured this in another event, with the panels rotated out of the rain
pub const RAIN_DISTRIBUTION_CV_ROTATED: f64 = 0.22;

/// The share of its drip strip's water a bed keeps
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunoffCapture {
    pub plain_bed: f64,
    pub basin: f64,
}

const RUNOFF_CAPTURE: RunoffCapture = RunoffCapture {
    plain_bed: 0.5,
    basin: 0.8,
};

/// Both shares are modeling assumptions, so the claim ships unsourced with the nearest
/// measurement in its justification
pub fn runoff_capture_claim() -> Cited<RunoffCapture> {
    unsourced_claim(
        RUNOFF_CAPTURE,
        "A plain bed is taken to keep half the water in its drip strip, the strip of ground where a panel's runoff lands: the strip floods at several times the rain rate and the rest runs to the path. A bed with a basin or swale along the strip is taken to keep four fifths. Both figures are modeling assumptions. The nearest measurement is Elamri et al. 2018's event 07: the top meter under the drip edge stored 6.7 of the 24.0 mm that landed on it, about a quarter to a third. That was one event on one silty soil with no basin",
        None,
    )
}

pub const RAIN_SHADOW_CAVEAT: &str = "The sheltered share and the drip strips (the ground where a panel's runoff lands) follow the array's layout seen from above, moved by this site's winds in rain hours. Where the weather record carries the wind's direction, each hour's rain is placed by that hour's wind, by direction and speed. Where it doesn't, every direction is taken as equally likely at the rain-hour mean speed. The rain shadow moves by the panel's height times the wind at panel height, divided by the raindrops' fall speed. Each hour's drops are sized from that hour's rain rate, and the rain is split into three equal parts by how fast the drops fall. A drizzle's small drops carry further than a downpour's, so the shadow's downwind edge is soft. A panel facing the wind catches more rain than its area seen from above, and one turned away catches less. A drip drifts as far as the wind carries a drop in its whole fall from the edge. Elamri et al. 2018's model sensitivity analysis found the wind mattered more than the rain amount, for panels 5 m up";

/// A function rather than a constant because the text prints the two measured coefficients of
/// variation, which the TypeScript's `trackerRainNote()` reads from here. Rust prints 2.13 and
/// 0.22 the way JavaScript does
pub fn tracker_rain_note() -> String {
    format!("A tracker is taken to lie flat in rain, the position it's parked in at night and the one that shelters most, with half its runoff going to each long edge. In practice one edge takes the lot: Elamri et al. 2018 measured a flat 2 m panel's whole catchment landing in one 0.3 m collector at a single edge, so a bed beside a flat tracker gets either twice what the app draws or none, and which edge depends on the tracker's own lean. Flat, its runoff leaves the edge through outlets about 20 cm wide (Elamri et al. 2018), so the strip is a line of puddles the model averages along. Elamri et al. 2018 measured how unevenly the water landed across a row: a coefficient of variation of {RAIN_DISTRIBUTION_CV_FLAT} under a flat panel in one event, and {RAIN_DISTRIBUTION_CV_ROTATED} in another where they rotated the panels out of the rain, a schedule no tracker here runs")
}

/// The bed's rain after the panels: the share they intercept, the share reaching the bed
/// directly, and the drip strip's water after what the bed's capture keeps
pub fn panel_rain_split(rain: &BedRain, has_basin: bool) -> PanelRainSplit {
    let capture = if has_basin {
        RUNOFF_CAPTURE.basin
    } else {
        RUNOFF_CAPTURE.plain_bed
    };
    PanelRainSplit {
        intercepted_fraction: rain.sheltered_fraction,
        reaching_bed_fraction: 1.0 - rain.sheltered_fraction,
        drip_multiple: rain.drip_multiple * capture,
        crossings: rain.crossings.clone(),
    }
}
