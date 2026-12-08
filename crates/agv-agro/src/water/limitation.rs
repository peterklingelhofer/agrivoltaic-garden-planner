//! The site's water limitation, the graded gate of Decision Record 6, and the words it's read in

use serde::{Deserialize, Serialize};

use super::{
    at, daily_rainfall_from_normals, effective_root_depth_m, run_water_balance,
    soil_water_capacity, to_fixed_0, BalanceDay, BalanceOptions, Et0Method, ReferenceEt,
    ShadeBenefitStatus, SoilTexture, WaterLimitation,
};
use crate::band::{banded, interval, IntervalKind, UncertaintyContribution, UncertaintySource};
use crate::text::percent;

/// A reference rooting depth for the site-level index, in the FAO-56 vegetable band
pub const SITE_REFERENCE_ROOT_DEPTH_M: f64 = 0.5;

/// FAO-56 chapter 8: "A value of 0.50 for p is commonly used for many crops"
pub const SITE_REFERENCE_DEPLETION_FRACTION: f64 = 0.5;

/// A boolean gate at an aridity index of 0.65 fires where rainfall covers under 65 percent of
/// reference demand. The graded index is the season deficit fraction, so the same site sits near
/// 0.35 and the two agree at the boundary
pub const WATER_LIMITED_INDEX: f64 = 0.35;

/// What the site-level index reads: a year of reference ET, the monthly rain normals and the soil
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterLimitationInput {
    pub et0: ReferenceEt,
    pub monthly_precip_mm: Vec<f64>,
    pub texture: SoilTexture,
    pub soil_depth_m: f64,
}

/// The reference crop's days: full cover and a basal coefficient of 1, drawing each day's
/// reference ET against that day's rain
fn reference_balance_days(et0: &ReferenceEt, rainfall: &[f64]) -> Vec<BalanceDay> {
    et0.daily_mm
        .iter()
        .enumerate()
        .map(|(day, &value)| BalanceDay {
            et0_mm: value,
            rainfall_mm: at(rainfall, day),
            irrigation_mm: 0.0,
            kcb: 1.0,
            canopy_cover_fraction: 1.0,
        })
        .collect()
}

/// The graded water limitation of Decision Record 6: the season deficit fraction of the reference
/// crop on the site's rain normals, with the soil holding the middle of its texture's available
/// water. The band is the same run at the range's two ends, and since more water held leaves a
/// smaller deficit, its lower end comes from the high capacity and its upper end from the low
pub fn water_limitation_of(input: &WaterLimitationInput) -> WaterLimitation {
    let capacity = soil_water_capacity(
        input.texture,
        effective_root_depth_m(SITE_REFERENCE_ROOT_DEPTH_M, input.soil_depth_m),
    );
    let rainfall = daily_rainfall_from_normals(&input.monthly_precip_mm);
    let days = reference_balance_days(&input.et0, &rainfall);
    let deficit_at = |total_available_water_mm: f64| {
        run_water_balance(
            &days,
            &BalanceOptions {
                total_available_water_mm,
                depletion_fraction: SITE_REFERENCE_DEPLETION_FRACTION,
                total_evaporable_mm: capacity.total_evaporable_mm,
                readily_evaporable_mm: capacity.readily_evaporable_mm,
                auto_irrigate: false,
            },
        )
        .deficit_fraction
    };

    let low = capacity.total_available_water_mm.lower;
    let high = capacity.total_available_water_mm.upper;
    let index = deficit_at((low + high) / 2.0);
    let at_low = deficit_at(low);
    let at_high = deficit_at(high);
    let annual_precip_mm = input
        .monthly_precip_mm
        .iter()
        .fold(0.0, |total, value| total + value);
    WaterLimitation {
        index,
        band: banded(
            interval(at_high, at_low),
            0.8,
            IntervalKind::Range,
            UncertaintySource::SoilWater,
            vec![UncertaintyContribution {
                source: UncertaintySource::SoilWater,
                half_width_fraction: (at_low - at_high).abs() / 2.0,
                note: format!(
                    "Available water for a {} spans {} to {} mm in the reference root zone",
                    input.texture.as_str(),
                    to_fixed_0(low),
                    to_fixed_0(high)
                ),
            }],
        ),
        aridity_index: if input.et0.annual_mm <= 0.0 {
            1.0
        } else {
            annual_precip_mm / input.et0.annual_mm
        },
        reference_et_mm: input.et0.annual_mm,
        rainfall_mm: annual_precip_mm,
        method: input.et0.method,
        fallback_reason: input.et0.fallback_reason.clone(),
        limited: index >= WATER_LIMITED_INDEX,
    }
}

/// The method's name as the water pane prints it
pub fn et0_method_label(method: Et0Method) -> &'static str {
    match method {
        Et0Method::Fao56PenmanMonteith => "FAO-56 Penman-Monteith",
        Et0Method::HargreavesSamani => "Hargreaves-Samani",
    }
}

/// The graded form of the water-limitation gate in Decision Record 6. `WATER_LIMITED_INDEX` is the
/// foot of the ramp, so no site at or below it can earn a bonus, and the scale then rises
/// continuously to one where rainfall covers none of season demand. An arid site sits high on the
/// ramp, a temperate garden at its foot.
///
/// It asks for the index alone, so a surface holding a year's index without the whole limitation
/// behind it (a season's `YearSummary`) can ask this same question
pub fn shade_benefit_scale(index: f64) -> f64 {
    ((index - WATER_LIMITED_INDEX) / (1.0 - WATER_LIMITED_INDEX)).clamp(0.0, 1.0)
}

/// Whether the site earns the shade benefit, how much of it, and the reason in words
pub fn shade_benefit_status_of(limitation: &WaterLimitation) -> ShadeBenefitStatus {
    let scale = shade_benefit_scale(limitation.index);
    let deficit = format!(
        "Rain leaves {} of the season's water demand unmet",
        percent(limitation.index)
    );
    let threshold = percent(WATER_LIMITED_INDEX);
    ShadeBenefitStatus {
        active: scale > 0.0,
        scale,
        reason: if scale > 0.0 {
            format!("{deficit}, above the {threshold} threshold where the shade benefit starts")
        } else {
            format!("{deficit}, at or below the {threshold} threshold where the shade benefit starts. The 2 to 3 times gains Barron-Gafford et al. 2019 measured in Arizona come from relieved water stress and don't transfer to a garden this well watered, so panel shade earns no yield bonus here")
        },
    }
}

/// The readout's verdict and the note under it, `{ verdict, note }` in the TypeScript
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaterLimitationDescription {
    pub verdict: String,
    pub note: String,
}

/// The verdict is the readout's value, and the note under it is the index, its band and the two
/// totals it comes from. The band's label comes from the caller, which names the interval kind
/// (src/ui/format.ts). The ET0 method isn't repeated here: the readout beside this one names it
pub fn describe_water_limitation(
    limitation: &WaterLimitation,
    band_label: &str,
) -> WaterLimitationDescription {
    WaterLimitationDescription {
        verdict: if limitation.limited {
            "Limited"
        } else {
            "Not limited"
        }
        .to_owned(),
        note: format!(
            "Rain leaves {} of the season's water demand unmet ({band_label}: {} to {}). {} mm of rain against {} mm of demand.",
            percent(limitation.index),
            percent(limitation.band.interval.lower),
            percent(limitation.band.interval.upper),
            to_fixed_0(limitation.rainfall_mm),
            to_fixed_0(limitation.reference_et_mm),
        ),
    }
}

/// The soil-moisture and air-temperature responses flip sign between arid and temperate sites,
/// and frost, dew and wind shelter have no quantified figure anywhere in the corpus
pub const UNQUANTIFIED_MICROCLIMATE_CAVEAT: &str = "Every figure here is modeled from a typical weather year for this site. It leaves out how panels change soil moisture and air temperature, which can go either way depending on the climate. It also leaves out frost, dew and wind, which no cited study puts a number on.";
