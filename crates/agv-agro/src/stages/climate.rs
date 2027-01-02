//! The climate gate, stage 1 of Decision Record 10, from `src/recommend/stages/climate-gate.ts`:
//! hardiness for perennials, chill for the crops that need it, degree-days against the season, the
//! day length for a short-day crop, the ECOCROP envelope and the cold winter a few wild plants
//! need. Each gate refuses with the cause, how close the crop came and the sentence a grower reads.
//!
//! Every gate reads the site, and reads it the same for a bed under a panel as for a bed in the
//! open. Only the light gate is per bed, and Decision Record 2.7 is why: the measured under-panel
//! air-temperature effects contradict each other between climates, so no per-bed adjustment here
//! can be defended. `clock::frost_reading` reports the geometry that would drive one, in words, and
//! derives nothing from it. Should a measured figure arrive, two of these move in opposite
//! directions: milder nights under an array would lengthen the frost-free window and shorten the
//! chill `chill_gate` reads, while the shade cuts the degree-days `season_gdd_gate` reads.
//!
//! The catalog's growing window and its southern mirror live here too, because the light gate and
//! the calendar read them as this gate does

use serde::{Deserialize, Serialize};

use super::membership::{ecocrop_membership, EcocropObservation, MembershipScore};
use crate::clock::{
    day_label, day_length_hours, forward_days, math_round, months_in_window, wrap_day,
    DAYS_PER_YEAR,
};
use crate::site::DEFAULT_FROST_PERCENTILE;
use crate::text::{js_number, to_fixed};
use crate::types::{
    ChillMetric, Crop, ExceedancePercentile, GrowingWindow, HardinessRating, LifeCycle,
    LimitingFactor, LimitingFactorKind, PhotoperiodRefusal, PhotoperiodResponse,
    PhotoperiodTrigger, PipelineStage, Site,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateOutcome {
    pub passed: bool,
    pub limiting: Option<LimitingFactor>,
}

pub const PASSED: GateOutcome = GateOutcome {
    passed: true,
    limiting: None,
};

/// A refusal by the climate gate, which every refusal in this file is
fn fail(cause: LimitingFactorKind, membership: f64, explanation: String) -> GateOutcome {
    GateOutcome {
        passed: false,
        limiting: Some(LimitingFactor {
            stage: PipelineStage::ClimateGate,
            cause,
            membership,
            explanation,
        }),
    }
}

pub fn is_perennial(crop: &Crop) -> bool {
    matches!(
        crop.life_cycle,
        LifeCycle::Perennial | LifeCycle::WoodyPerennial
    )
}

/// The coldest extreme minimum among the site's temperature schemes, `isTemperatureHardiness` in
/// the TypeScript, and 0 where it has none. Only the temperature schemes gate: an NRCan zone is a
/// score on a composite index with no temperature to read, so a Canadian site gates on its
/// derived temperature rating and its published zone informs the grower without touching the filter
/// (Decision Record 9)
pub fn site_extreme_min_c(site: &Site) -> f64 {
    let mut coldest = f64::INFINITY;
    for rating in &site.hardiness {
        match rating {
            HardinessRating::Usda2023 {
                extreme_min_temp_c, ..
            }
            | HardinessRating::Rhs {
                extreme_min_temp_c, ..
            } => coldest = coldest.min(*extreme_min_temp_c),
            HardinessRating::Nrcan { .. } => {}
        }
    }
    if coldest.is_finite() {
        coldest
    } else {
        0.0
    }
}

/// Hardiness gates perennials only, against the coldest extreme the site's temperature schemes
/// give. Filtering an annual vegetable by hardiness zone is a category error (Decision Record 2.6)
pub fn hardiness_gate(crop: &Crop, site: &Site) -> GateOutcome {
    if !is_perennial(crop) {
        return PASSED;
    }
    let Some(limit) = &crop.cold_hardiness_min_c else {
        return PASSED;
    };
    let limit = *limit.value();
    let extreme = site_extreme_min_c(site);
    if extreme >= limit {
        return PASSED;
    }
    fail(
        LimitingFactorKind::Hardiness,
        0.0,
        format!(
            "The year's lowest temperature here averages {} C, below this crop's {} C cold limit",
            to_fixed(extreme, 1),
            to_fixed(limit, 1),
        ),
    )
}

fn site_chill(site: &Site, metric: ChillMetric) -> f64 {
    match metric {
        ChillMetric::ChillingHours => site.chill.chilling_hours,
        ChillMetric::UtahChillUnits => site.chill.utah_chill_units,
        ChillMetric::DynamicChillPortions => site.chill.dynamic_chill_portions,
    }
}

/// The words a sentence names each chill metric by. The TypeScript's `CHILL_METRIC_LABEL` record,
/// as a match so no metric can miss its label
pub const fn chill_metric_label(metric: ChillMetric) -> &'static str {
    match metric {
        ChillMetric::ChillingHours => "chilling hours",
        ChillMetric::UtahChillUnits => "Utah chill units",
        ChillMetric::DynamicChillPortions => "chill portions",
    }
}

/// Chill is compared like with like and never converted. Luedeling and Brown measured a CH to CP
/// ratio spanning 0 to 34 across global sites, so the three metrics aren't interconvertible
/// (Decision Record 10)
pub fn chill_gate(crop: &Crop, site: &Site) -> GateOutcome {
    let Some(requirement) = crop.chill else {
        return PASSED;
    };
    let available = site_chill(site, requirement.metric);
    if available >= requirement.amount {
        return PASSED;
    }
    fail(
        LimitingFactorKind::Chill,
        (available / requirement.amount.max(1.0)).max(0.0),
        format!(
            "This site accumulates about {} {}, fewer than the {} this crop needs to break dormancy cleanly",
            js_number(math_round(available)),
            chill_metric_label(requirement.metric),
            js_number(requirement.amount),
        ),
    )
}

/// The first day at or after `from` that's shorter than the crop's critical length and starts a run
/// of days that stay shorter for its days to a harvest, rounded up to whole days. A `from` already
/// inside a run that lasts long enough gives `from` itself. `None` where no day of the next year
/// starts such a run. Day length is `day_length_hours`, the geometric day with no twilight, and the
/// calendar dates a short-day harvest from this same day (Decision Record 29)
pub fn short_days_from(trigger: &PhotoperiodTrigger, latitude_deg: f64, from: f64) -> Option<f64> {
    let run_days = trigger.to_harvest_days.ceil().max(1.0);
    let is_short = |offset: f64| {
        day_length_hours(latitude_deg, wrap_day(from + offset)) < trigger.critical_hours
    };
    let mut offset = 0.0;
    while offset < f64::from(DAYS_PER_YEAR) {
        let mut length = 0.0;
        while length < run_days && is_short(offset + length) {
            length += 1.0;
        }
        if length == run_days {
            return Some(wrap_day(from + offset));
        }
        // every start inside this stretch is cut short by the same long day, so try the day after it
        offset += length + 1.0;
    }
    None
}

/// A crop whose flowering, or whose harvested root or tuber, starts only once days shorten has to
/// reach a run of short days that lasts its days to a first harvest, and then that harvest before
/// the site's first fall freeze. `short_days_from` finds the first such day past midsummer, and the
/// calendar dates the harvest from the same day. Where no run lasts long enough the crop is
/// refused, frost or not. Past that a frost-free site passes, and so does a crop with no day-length
/// figures. Day length is all it reads, so it's lenient where an autumn turns cool before the frost
/// (Decision Record 29)
pub fn photoperiod_gate(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
) -> GateOutcome {
    let Some(trigger) = &crop.photoperiod else {
        return PASSED;
    };
    let latitude = site.location.latitude_deg;
    // June 21 in the north and December 21 in the south
    let midsummer = if latitude >= 0.0 { 172.0 } else { 355.0 };
    let short_from = short_days_from(trigger, latitude, midsummer);
    let hours = js_number(trigger.critical_hours);
    let flowers = trigger.triggers == PhotoperiodResponse::Flowering;
    let need = if flowers {
        "flower"
    } else {
        "form the roots or tubers it's grown for"
    };
    let Some(short_from) = short_from else {
        // a run of one day finds any short day at all, which tells a year with none from a year
        // whose short days never last long enough
        let one_day = PhotoperiodTrigger {
            to_harvest_days: 1.0,
            ..trigger.clone()
        };
        let explanation = match short_days_from(&one_day, latitude, midsummer) {
            None => format!(
                "Days here never get shorter than {hours} hours, which this crop needs to {need}"
            ),
            Some(_) => format!(
                "Days here never stay shorter than {hours} hours long enough for this crop to {need}"
            ),
        };
        return fail(
            LimitingFactorKind::Photoperiod {
                reason: PhotoperiodRefusal::Latitude,
            },
            0.0,
            explanation,
        );
    };
    let Some(curve) = site.frost.first() else {
        return PASSED;
    };
    if *curve.frost_free.at(frost_percentile) {
        return PASSED;
    }
    let offset = forward_days(midsummer, short_from);
    let freeze_day = *curve.first_fall_freeze.at(frost_percentile);
    let freeze_offset = forward_days(midsummer, freeze_day);
    if offset + trigger.to_harvest_days <= freeze_offset {
        return PASSED;
    }
    let verb = if flowers {
        "flower and give a first harvest"
    } else {
        need
    };
    fail(
        LimitingFactorKind::Photoperiod {
            reason: PhotoperiodRefusal::Frost,
        },
        ((freeze_offset - offset) / trigger.to_harvest_days).clamp(0.0, 1.0),
        format!(
            "Days here get shorter than {hours} hours only on {}, and this crop needs about {} days after that to {verb}, past the first fall frost around {}",
            day_label(short_from),
            js_number(math_round(trigger.to_harvest_days)),
            day_label(freeze_day),
        ),
    )
}

/// The top of the chilling band, copied from `CHILL_CEILING_C` in `src/data/agronomy.ts`, where
/// an hour counts toward winter chill when the air is between freezing and this. The same figure
/// marks a cold winter for `cold_winter_gate`: a place whose coldest month averages above it
/// accumulates little chill. The chill accumulation in `site::agronomy` reads the same figure
/// through its re-export, so this is the crate's one copy (Decision Record 25)
pub const CHILL_CEILING_C: f64 = 7.2;

/// A plant recorded wild only where winters are cold needs one. The hardiness gate asks whether
/// winter is too cold for a perennial, and this asks the opposite, whether it's cold enough, of the
/// few rows whose envelope can't: ramps, western wild ginger and eastern teaberry carry a
/// cool-perennial envelope whose growing-season temperatures a highland tropical site meets in
/// every month, so without this gate Nairobi would rank all three above every vegetable in a shaded
/// bed. The line is the top of the chilling band: a coldest month averaging above it accumulates
/// little chill, and none of these grows there (Decision Record 25)
pub fn cold_winter_gate(crop: &Crop, site: &Site) -> GateOutcome {
    if !crop.cold_winter_only {
        return PASSED;
    }
    // `Math.min(...normals)`, folded from infinity as JavaScript folds it. The twelve normals are
    // never empty, so the infinity an empty list gives never reaches the sentence
    let coldest = site
        .normals
        .monthly_mean_temp_c
        .iter()
        .fold(f64::INFINITY, |coldest, &month| coldest.min(month));
    if coldest <= CHILL_CEILING_C {
        return PASSED;
    }
    fail(
        LimitingFactorKind::ColdWinter,
        0.0,
        format!(
            "The coldest month here averages {} C, above {} C, the warmest an hour can be and still count toward winter chill. This plant is recorded wild only where winters are cold",
            to_fixed(coldest, 1),
            js_number(CHILL_CEILING_C),
        ),
    )
}

/// Whichever of the two bases the season's supply is kept on, 10 C or 4.4 C, sits nearer the
/// crop's own, a tie going to 10 C. A crop with no thermal figures reads base 10 C
fn supply_base(crop: &Crop) -> f64 {
    let base = crop.thermal.map_or(10.0, |thermal| thermal.gdd_base_c);
    if (base - 10.0).abs() <= (base - 4.4).abs() {
        10.0
    } else {
        4.4
    }
}

/// A crop's degree-days to maturity carried to the base its supply is counted on: the need over
/// its own base, plus the gap between the two bases for each of its days to maturity, rounded so
/// a sentence prints the figure that was compared. 0 for a crop with no thermal figures
pub fn season_gdd_needed(crop: &Crop) -> f64 {
    crop.thermal.map_or(0.0, |thermal| {
        let gap = (thermal.gdd_base_c - supply_base(crop)).max(0.0);
        thermal.gdd_to_maturity + math_round(gap * thermal.days_to_maturity)
    })
}

/// The degree-days the site's season at this frost risk supplies on whichever of its two bases,
/// 10 C or 4.4 C, sits nearer the crop's own, a tie going to 10 C. A crop with no thermal figures
/// reads base 10 C
pub fn season_gdd_available(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
) -> f64 {
    let season = site.season_gdd.at(frost_percentile);
    if supply_base(crop) == 10.0 {
        season.base_10c
    } else {
        season.base_4c
    }
}

/// The frost risk a crop's season is read at: the grower's own, and the default for a crop with a
/// sow window of its own, which is planted and ripens on its own days whatever risk the grower takes
pub fn season_risk(crop: &Crop, frost_percentile: ExceedancePercentile) -> ExceedancePercentile {
    if crop.sow_window.is_some() {
        DEFAULT_FROST_PERCENTILE
    } else {
        frost_percentile
    }
}

/// The filter that decides whether an annual can finish, and the one most garden apps omit:
/// degree-days against the season (Decision Record 2.6).
///
/// A crop's need is counted over its own base, and the supply can be counted over a cooler one,
/// where the same day holds more. So the need is carried to the supply's base first, by the gap
/// between the two for each of the crop's days to maturity. Okra needs 432 over 12.8 C in 60 days,
/// which is 600 over 10 C, and Bergen's season holds 559 on NASA POWER's record at the default
/// risk. That's exact where the crop finishes in its catalog days and each of them is warmer than
/// its base. A cooler place takes it more days, each with a gap of its own, so the need there is
/// higher and the gate errs toward letting a crop in.
///
/// A crop with a sow window of its own is in the ground through months the frost-free season
/// leaves out. So it's given the season's warmth a day for its own days to maturity, and a season
/// as long as the crop or longer is counted as it is
pub fn season_gdd_gate(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
) -> GateOutcome {
    let Some(thermal) = crop.thermal else {
        return PASSED;
    };
    let frost_percentile = season_risk(crop, frost_percentile);
    let available = season_gdd_available(crop, site, frost_percentile);
    let needed = season_gdd_needed(crop);
    let counted = if crop.sow_window.is_some() {
        let season_days = season_length_days(site, frost_percentile);
        available * (thermal.days_to_maturity / season_days.max(1.0)).max(1.0)
    } else {
        available
    };
    if counted >= needed {
        return PASSED;
    }
    fail(
        LimitingFactorKind::SeasonGdd,
        (counted / needed.max(1.0)).max(0.0),
        format!(
            "The frost-free season at the {} percent risk level supplies about {} degree-days (each day's warmth above a base temperature, added up), fewer than the {} this crop needs to reach maturity",
            u8::from(frost_percentile),
            js_number(math_round(available)),
            js_number(needed),
        ),
    )
}

/// The frost-free days at this risk, the whole year where the site has no frost curve
pub fn season_length_days(site: &Site, frost_percentile: ExceedancePercentile) -> f64 {
    site.frost
        .first()
        .map_or(f64::from(DAYS_PER_YEAR), |curve| {
            *curve.frost_free_days.at(frost_percentile)
        })
}

/// The mean of the site's monthly mean temperatures over the crop's growing window at its latitude
pub fn growing_season_mean_temp_c(crop: &Crop, site: &Site) -> f64 {
    let window = growing_window_for(crop, site.location.latitude_deg);
    // zero-based, so each one indexes the January-first normals as `month - 1` does in TypeScript
    let months = months_in_window(window);
    let mut total = 0.0;
    for &month in &months {
        total += site
            .normals
            .monthly_mean_temp_c
            .get(month as usize)
            .copied()
            .unwrap_or(0.0);
    }
    if months.is_empty() {
        0.0
    } else {
        total / months.len() as f64
    }
}

/// ECOCROP's temperature range describes a crop's growing cycle, so an annual is judged on the mean
/// of its own window, the only months it's in the ground. A perennial stands in the bed every
/// month, so the hottest month is a temperature it has to survive, and scoring it on its window
/// alone would be the mirror image of the category error Decision Record 2.6 names: a spring
/// woodland ephemeral would read as a fine Phoenix crop on a 23 C March-to-May mean while the 35 C
/// July it can't walk away from went unchecked. Liebig's law again, one level up: the crop is held
/// to the worse of the two, so the limiting parameter reported is the one that bites.
///
/// Only the hot limb is added, and only for perennials. Winter has its own gate, the mean annual
/// extreme minimum against the crop's cold hardiness, and reading the coldest month against the
/// ECOCROP floor as well would count winter twice and rule out every dormant temperate perennial,
/// an apple in Minnesota included. A whole-year mean would be worse than either limb: averaging a
/// lethal July with a mild January hides both
pub fn ecocrop_score(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
    irrigation_available: bool,
) -> MembershipScore {
    let score_at = |mean_temp_c: f64| {
        ecocrop_membership(
            &crop.envelope,
            &EcocropObservation {
                mean_temp_c,
                // folded from 0 as `reduce` folds it, where `Iterator::sum` would start at -0.0
                annual_rainfall_mm: site
                    .normals
                    .monthly_precip_mm
                    .iter()
                    .fold(0.0, |total, &month| total + month),
                season_length_days: season_length_days(site, frost_percentile),
                koppen_code: site.koppen_code.clone(),
            },
            irrigation_available,
        )
    };
    let in_season = score_at(growing_season_mean_temp_c(crop, site));
    if !is_perennial(crop) {
        return in_season;
    }
    // `Math.max(...normals)`, folded from minus infinity as JavaScript folds it. The twelve normals
    // are never empty
    let hottest = site
        .normals
        .monthly_mean_temp_c
        .iter()
        .fold(f64::NEG_INFINITY, |hottest, &month| hottest.max(month));
    let hottest_month = score_at(hottest);
    if hottest_month.overall < in_season.overall {
        hottest_month
    } else {
        in_season
    }
}

/// Refuses a crop whose ECOCROP score at this site is 0, naming the parameter that zeroed it
pub fn ecocrop_gate(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
    irrigation_available: bool,
) -> GateOutcome {
    let score = ecocrop_score(crop, site, frost_percentile, irrigation_available);
    if score.overall > 0.0 {
        return PASSED;
    }
    fail(
        LimitingFactorKind::FaoEcocrop {
            parameter: score.limiting_parameter,
        },
        score.overall,
        format!(
            "This site is outside the {} range ECOCROP gives for this crop (FAO's database of the conditions crops tolerate)",
            score.limiting_parameter.as_str(),
        ),
    )
}

/// Stage 1 of Decision Record 10: the six gates, the first refusal the answer. All six are worked
/// out, as the TypeScript's array works them out, and none of them reads another. The envelope is
/// read as on an irrigated bed, so rainfall never refuses a crop here. The cold winter goes last:
/// where the envelope itself refuses a plant, as a desert July refuses ramps, that's the reason a
/// grower is given, and the winter is named only for a site the envelope would otherwise admit
/// (Decision Record 25)
pub fn climate_gate(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
) -> GateOutcome {
    for outcome in [
        hardiness_gate(crop, site),
        chill_gate(crop, site),
        season_gdd_gate(crop, site, frost_percentile),
        photoperiod_gate(crop, site, frost_percentile),
        ecocrop_gate(crop, site, frost_percentile, true),
        cold_winter_gate(crop, site),
    ] {
        if !outcome.passed {
            return outcome;
        }
    }
    PASSED
}

/// How well the site's climate suits the crop, 0 to 1: its ECOCROP score, which the ranking weighs
pub fn climate_fit(
    crop: &Crop,
    site: &Site,
    frost_percentile: ExceedancePercentile,
    irrigation_available: bool,
) -> f64 {
    ecocrop_score(crop, site, frost_percentile, irrigation_available).overall
}

/// Catalog growing windows are authored for the northern hemisphere, so south of the equator each
/// end moves half a year on, January to July and July to January. `(month % 12 + 5) % 12 + 1` is
/// the TypeScript's `((month + 5) % 12) + 1` for every month, without the overflow a month near
/// `u32::MAX` would reach
pub fn mirror_growing_window(window: GrowingWindow) -> GrowingWindow {
    let shift = |month: u32| (month % 12 + 5) % 12 + 1;
    GrowingWindow {
        start_month: shift(window.start_month),
        end_month: shift(window.end_month),
    }
}

/// The crop's catalog window at this latitude, mirrored south of the equator. `growingWindowFor` in
/// `src/data/crops.ts`, which the light gate and the calendar share. The site's own window, read
/// off its frost curve, is `clock::growing_window_for`, as `src/sim/growing-window.ts` holds the
/// TypeScript's function of that name
pub fn growing_window_for(crop: &Crop, latitude_deg: f64) -> GrowingWindow {
    if latitude_deg >= 0.0 {
        crop.window
    } else {
        mirror_growing_window(crop.window)
    }
}
