//! One season of the garden, on one year, as a value, from `src/simulation/season.ts` (Decision
//! Record 14).
//!
//! The recommendation pipeline is the science run on the typical year with no history, and this is
//! the same science run on the year that happened, with the ground remembering. Per planting, in
//! the order a grower meets them: the ground can refuse it (rotation), the climate can refuse it
//! (the pipeline's own gate), the soil can refuse it (pH), the bed's light can refuse it (the crop's
//! light limits), the year's frost can kill it, the year's season can be too short for it, and only
//! then is there a harvest, drawn inside the literature's band and cut by thirst, by pests and by
//! the companions it grew beside. Every term is the planner's own, or is declared unsourced where
//! it isn't.
//!
//! The light is asked before the frost, and the TypeScript asked it last. The other gates run in the
//! TypeScript's order, every sentence is its word for word, and every draw is `unit` on the same
//! three integers, so a garden seeded in the browser replays here

use serde::{Deserialize, Serialize};

use super::coach::{advise, approx_percent};
use super::economy::{
    build_cost_usd_band, electricity_value, payback_of, price_in_use, typed_cost_of,
};
use super::evidence::{code_of, hidden_truth, measured_effect_like, unit};
use super::history::history_by_year;
use super::pests::{
    crowding_of, heat_ratio, is_pest_kind, pest_suppression, pest_yield_loss, untreated_pressure,
};
use super::year::SeasonYear;
use crate::band::{band_midpoint, Banded};
use crate::calendar::{frost_hardy, indoor_raising_days, site_maturity_days};
use crate::clock::{forward_days, season_anchors, wrap_day_of_year};
use crate::energy::{chain_options_for, pv_energy_report};
use crate::laub::laub_curve;
// the plant age the space stage reads a mature footprint at, which `season.ts` also takes from
// the pipeline
use crate::recommend::DEFAULT_TARGET_YEAR;
use crate::shade_response::estimate_yield;
use crate::stages::{
    climate_gate, crowding_yield_penalty, is_perennial, light_gate, rotation_violation,
    rule_applies_in_context, soil_water_stage, space_stage, InteractionContext,
};
use crate::text::{js_number, percent, to_fixed};
use crate::types::{
    Bed, BedLight, CompanionRule, Crop, DtmReference, EconomyInputs, EffectMetric,
    ExceedancePercentile, FunctionalGroups, GardenPlot, OutcomeKind, PartitionedCompanionRules,
    Planting, PlantingOutcome, PlantingScale, RetailPrice, RotationConstraint,
    ScorableCompanionRule, SeasonEconomy, SeasonRecord, SeasonReport, Site, Valence,
};

/// What a season is run on, the TypeScript's `SeasonInput` field for field, plus the functional
/// groups the TypeScript reads as a module constant
#[derive(Debug, Clone, Copy)]
pub struct SeasonInput<'a> {
    /// The site's typical year, which the year's pest heat is scaled against
    pub site: &'a Site,
    /// The year the season runs on, whose weather drives the energy report
    pub year: &'a SeasonYear,
    pub plot: &'a GardenPlot,
    /// The bake, per bed, on the typical year: shade is geometry and the year varies the rest
    pub bed_light: &'a [BedLight],
    pub catalog: &'a [Crop],
    pub rules: &'a PartitionedCompanionRules,
    pub rotation: &'a [RotationConstraint],
    pub history: &'a [SeasonRecord],
    /// One-based: the season about to be run
    pub season: u32,
    pub seed: u32,
    pub frost_percentile: ExceedancePercentile,
    /// What a kilowatt-hour costs to buy at this site, the average of its US state, or `None` where
    /// there's no such price, which is everywhere off the US grid. `None` leaves the year's
    /// electricity unvalued, because a borrowed price is worse than no price
    pub retail_price: Option<&'a RetailPrice>,
    /// What the grower typed about money, which stands in for the price and the benchmark where
    /// typed
    pub economy_inputs: &'a EconomyInputs,
    /// The table a group endpoint of a rule resolves through, the resolved companions' own
    pub functional_groups: &'a FunctionalGroups,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriedRule {
    pub rule_id: String,
    pub bed_id: String,
    pub realized: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonResult {
    pub report: SeasonReport,
    /// What stood in each bed, for the ground to remember
    pub records: Vec<SeasonRecord>,
    pub tried: Vec<TriedRule>,
}

const LOG_FLOOR: f64 = 1e-4;

/// What this season brought in, drawn inside the literature's own band.
///
/// The band is Laub's 95% confidence interval, symmetric in log space, so the draw is uniform in
/// log space between its bounds. That's the whole of the season's luck: no invented variance, and
/// a bed under panels varies exactly as much as the meta-analysis says the answer is unsure.
/// Decision Record 7 notes a single garden sits at the plot scale the authors call more uncertain
/// than the interval, so this is the optimistic end of honest (Decision Record 14.2). `log10` and
/// `powf` are the platform's, as `Math.log10` and `**` are JavaScriptCore's. `simulate_season`
/// draws every harvest with it, and so does the game's day loop in `game/crates/rules`
pub fn draw_in_band(band: &Banded, draw: f64) -> f64 {
    let low = f64::max(band.interval.lower, LOG_FLOOR).log10();
    let high = f64::max(band.interval.upper, LOG_FLOOR).log10();
    10f64.powf(low + (high - low) * draw)
}

/// Only a rule whose figure is a harvest may multiply a harvest: eight of the twelve aren't
fn measures_yield(rule: &ScorableCompanionRule) -> bool {
    matches!(
        rule.effect_metric,
        EffectMetric::Ler | EffectMetric::YieldPct
    )
}

/// What a measured rule multiplies a harvest by: its figure as measured, minus what the companion
/// costs the bed, since an intercrop that is pure upside is the one thing a land equivalent ratio
/// isn't. `None` for a rule whose figure isn't a harvest
fn harvest_multiplier(rule: &ScorableCompanionRule) -> Option<f64> {
    measures_yield(rule)
        .then(|| f64::max(0.0, band_midpoint(&rule.effect) - rule.competition_penalty))
}

/// Whether a measured rule can lend a true folklore claim its effect on a harvest: its figure is a
/// harvest, and it moves the harvest the way the rule's valence says, up for a rule that helps and
/// down for one that harms. A folklore claim states no sign of its own, so this is where the sign
/// is kept: a nitrogen transfer that helps can't lend a figure that cuts a harvest, and neither
/// can the three sisters' LER, which nets 0.9 once its competition is paid
fn lends_to_a_harvest(rule: &ScorableCompanionRule) -> bool {
    harvest_multiplier(rule).is_some_and(|multiplier| match rule.valence {
        Valence::Positive => multiplier >= 1.0,
        Valence::Negative => multiplier <= 1.0,
        Valence::Neutral => false,
    })
}

/// An outcome with nothing grown, which a harvest fills in. `simulate_season` builds every
/// outcome on it, and so does the game's day loop in `game/crates/rules`
pub fn outcome_of(
    bed: &Bed,
    planting: &Planting,
    kind: OutcomeKind,
    explanation: String,
) -> PlantingOutcome {
    PlantingOutcome {
        bed_id: bed.id.clone(),
        planting_id: planting.id.clone(),
        crop_id: planting.crop_id.clone(),
        kind,
        band: None,
        realized: 0.0,
        pest_pressure: 0.0,
        drought_penalty: 0.0,
        companions: Vec::new(),
        tried: Vec::new(),
        explanation,
        frost_cut_day: None,
    }
}

/// "clubroot" out of "Plasmodiophora brassicae (clubroot)", or the whole name where there's none.
///
/// The TypeScript's `/\(([^)]+)\)/`, the first parenthesized group that isn't empty, as a scan: a
/// group can't hold a closing parenthesis, so each opening one is tried against the first closing
/// one after it, and an empty pair moves the search past itself
fn common_name(pathogen: &str) -> &str {
    let mut rest = pathogen;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        if close > 0 {
            return &after[..close];
        }
        rest = &after[close + 1..];
    }
    pathogen
}

/// Kinds where the plants were in the ground long enough for the ground to remember them.
/// `simulate_season` keeps a record of each outcome of these kinds, and so does the game's season
/// boundary in `game/crates/rules`. A crop left out for the climate, the soil or the bed's light
/// never went in, so those kinds aren't here
pub const REMEMBERED: [OutcomeKind; 4] = [
    OutcomeKind::Harvested,
    OutcomeKind::Frosted,
    OutcomeKind::Unripe,
    OutcomeKind::Unlit,
];

/// `cropById` from `src/data/crops.ts`
fn crop_by_id<'a>(catalog: &'a [Crop], id: &str) -> Option<&'a Crop> {
    catalog.iter().find(|crop| crop.id == id)
}

/// The sentence for a planting the ground refused: the plain name first and the Latin after it,
/// since a binomial alone reads as another language to most readers. `simulate_season` gives it
/// to each planting the rotation rule refuses, and the game's day loop in `game/crates/rules` to
/// each sowing it refuses
pub fn refusal(violation: &RotationConstraint) -> String {
    if violation.rotation_effective {
        format!(
            "This crop family grew here too recently and the soil still carries {}. The family needs {} years off this bed ({})",
            common_name(&violation.pathogen),
            violation.min_interval_years.unwrap_or(0),
            violation.pathogen,
        )
    } else {
        format!(
            "{} survives in this soil for {} to {} years, and no rest period clears it. {} ({})",
            common_name(&violation.pathogen),
            violation.inoculum_persistence_years_low,
            violation.inoculum_persistence_years_high,
            violation.alternative_control.as_deref().unwrap_or(""),
            violation.pathogen,
        )
        .trim()
        .to_owned()
    }
}

/// One season of the garden, on one year, as a value
pub fn simulate_season(input: &SeasonInput) -> SeasonResult {
    let SeasonInput {
        site,
        year,
        plot,
        catalog,
        rules,
        rotation,
        season,
        seed,
        frost_percentile,
        ..
    } = *input;
    let family_of = |id: &str| crop_by_id(catalog, id).map(|crop| crop.taxonomy.family.clone());
    let anchors = season_anchors(&year.site, frost_percentile);
    let ratio = heat_ratio(&year.site, site);
    let mut outcomes: Vec<PlantingOutcome> = Vec::new();
    let mut tried: Vec<TriedRule> = Vec::new();
    // what the rules that fired ask of a gardener, once across every bed: two beds undersown with
    // the same cover is one job to learn. A `Vec`, because the TypeScript's `Set` keeps the order
    // the jobs were first met in
    let mut management_tasks: Vec<String> = Vec::new();
    // every grade in the order the TypeScript spreads them, which sets the order of the lists and
    // of the products below
    let every_rule: Vec<CompanionRule> = rules
        .scorable
        .iter()
        .cloned()
        .map(CompanionRule::Scorable)
        .chain(
            rules
                .experimental
                .iter()
                .cloned()
                .map(CompanionRule::Experimental),
        )
        .chain(rules.folklore.iter().cloned().map(CompanionRule::Folklore))
        .collect();

    for bed in &plot.beds {
        let light = input.bed_light.iter().find(|entry| entry.bed_id == bed.id);
        let history = history_by_year(input.history, &bed.id, season);
        let bed_crops: Vec<(&Planting, Option<&Crop>)> = bed
            .plantings
            .iter()
            .map(|entry| (entry, crop_by_id(catalog, &entry.crop_id)))
            .collect();

        for &(planting, crop) in &bed_crops {
            let Some(crop) = crop else {
                continue;
            };
            let selected: Vec<&Crop> = bed_crops
                .iter()
                .filter(|(other, _)| other.id != planting.id)
                .filter_map(|&(_, other)| other)
                .collect();
            let context = InteractionContext {
                candidate: crop,
                selected: &selected,
                history_by_year: &history,
                family_of: &family_of,
                koppen_code: &year.site.koppen_code,
                scale: PlantingScale::Bed,
                functional_groups: input.functional_groups,
            };

            // a perennial that stood in this bed last season is still standing, and rotation is a
            // rule about what follows a crop: re-sowing every planting every season would ask it
            // of plants that never left, and ban a ramps bed from itself for forty years. In the
            // season it's first planted the rule applies as it does to anything else, as the
            // pipeline asks it too. The ground remembers it every season it stands, either way
            let standing = is_perennial(crop)
                && season
                    .checked_sub(1)
                    .and_then(|last| history.get(&last))
                    .is_some_and(|ids| ids.contains(&crop.id));

            let violation = if standing {
                None
            } else {
                rotation_violation(&context, rotation)
            };
            if let Some(violation) = violation {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Refused,
                    refusal(violation),
                ));
                continue;
            }

            let climate = climate_gate(crop, &year.site, frost_percentile);
            if !climate.passed {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Climate,
                    climate.limiting.map_or_else(
                        || "The climate here is outside this crop's range".to_owned(),
                        |limiting| limiting.explanation,
                    ),
                ));
                continue;
            }

            let soil = soil_water_stage(crop, bed, &year.site);
            if !soil.passed {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Soil,
                    soil.limiting.map_or_else(
                        || "This bed's soil is outside this crop's tolerated range".to_owned(),
                        |limiting| limiting.explanation,
                    ),
                ));
                continue;
            }

            // the bed's light, before the frost: a planting past its light limits never goes in, so
            // no frost takes it and the ground has nothing to remember
            let Some(light) = light else {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Unlit,
                    "The light in this bed hasn't been simulated yet. Run the light simulation first"
                        .to_owned(),
                ));
                continue;
            };
            let gate = light_gate(crop, light, &year.site, frost_percentile);
            if !gate.passed {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::TooDark,
                    gate.limiting.map_or_else(
                        || "Light at this crop's height is below its minimum".to_owned(),
                        |limiting| limiting.explanation,
                    ),
                ));
                continue;
            }

            // The frost this year had, against this planting's own dates. `season_anchors` on the
            // year's site returns the year's own two dates at any percentile, and `frost_hardy` is
            // the planner's reading of whether a crop minds one. A tender crop in the open before
            // the last spring frost is lost at sowing, one whose harvest starts after the first
            // fall frost is lost before it, and one that can't mature in the days between is
            // unripe. A hardy crop skips all three, because it overwinters.
            //
            // A crop of a class the calendar raises under cover is sown indoors, its raising days
            // before the day it's set out, and the frost it can meet is the one on that day. Read
            // as a seedling in frozen ground, the example garden's tomato (sown on day 88 to go
            // out on day 130, picked from September) would be lost to frost every season.
            // With no frost at this setting there's no freeze to ripen against, so nothing is
            // unripe
            let hardy = frost_hardy(crop, anchors.threshold_c) || anchors.frost_free;
            let window = anchors.frost_free_days;
            let sown_after = forward_days(anchors.last_spring_freeze, planting.sow_day);
            let raising_days = indoor_raising_days(crop.dli_class);
            let raised = raising_days > 0.0 && sown_after > window;
            let set_out_day = if raised {
                wrap_day_of_year(planting.sow_day + raising_days)
            } else {
                planting.sow_day
            };
            let out_after = forward_days(anchors.last_spring_freeze, set_out_day);
            if !hardy && out_after > window {
                let sown = if raised {
                    format!(
                        "Sown under cover on day {} and set out on day {}",
                        js_number(planting.sow_day),
                        js_number(set_out_day),
                    )
                } else {
                    format!("Sown on day {}", js_number(planting.sow_day))
                };
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Frosted,
                    format!(
                        "{sown}, outside this year's frost-free window from day {} to day {}. {} doesn't tolerate frost",
                        js_number(anchors.last_spring_freeze),
                        js_number(anchors.first_fall_freeze),
                        crop.label(),
                    ),
                ));
                continue;
            }
            let harvest_after =
                forward_days(anchors.last_spring_freeze, planting.harvest_start_day);
            if !hardy && harvest_after > window {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Frosted,
                    format!(
                        "The first fall frost came on day {}, before a harvest that starts on day {}",
                        js_number(anchors.first_fall_freeze),
                        js_number(planting.harvest_start_day),
                    ),
                ));
                continue;
            }
            // the maturity clock runs from the day the catalog's figure counts from: sowing, indoors
            // or out, for a sow-referenced figure, and the setting-out day for a transplant one. A
            // short-day crop's harvest can come later than its maturity days, so its planting's own
            // date counts where it's the later of the two
            let clock_from = if crop
                .thermal
                .is_some_and(|thermal| thermal.dtm_reference == DtmReference::Transplant)
            {
                set_out_day
            } else {
                planting.sow_day
            };
            let maturity = site_maturity_days(crop, &year.site, frost_percentile);
            let needed = if crop.photoperiod.is_none() {
                maturity
            } else {
                f64::max(
                    maturity,
                    forward_days(clock_from, planting.harvest_start_day),
                )
            };
            let days_to_frost = forward_days(clock_from, anchors.first_fall_freeze);
            if !hardy && needed > days_to_frost {
                outcomes.push(outcome_of(
                    bed,
                    planting,
                    OutcomeKind::Unripe,
                    format!(
                        "{} needs about {} days to mature here and this sowing had {} before the first fall frost",
                        crop.label(),
                        js_number(needed),
                        js_number(days_to_frost),
                    ),
                ));
                continue;
            }
            // a harvest window that runs past the first fall frost is cut short by it, and says so.
            // The draw below is for the whole window, since nothing here prices the days lost
            let frost_cut_day = (!hardy
                && forward_days(anchors.last_spring_freeze, planting.harvest_end_day) > window)
                .then_some(anchors.first_fall_freeze);

            let space = space_stage(crop, bed, &plot.arrays, DEFAULT_TARGET_YEAR);
            let estimate = estimate_yield(
                &crop.id,
                &bed.id,
                &laub_curve(crop.laub_group, crop.laub_group_note.as_deref()),
                gate.light.cumulative_rsr,
                crowding_yield_penalty(space.crowding_index),
                year.site.water_limitation.limited,
                &[],
                crop.full_sun_yield
                    .as_ref()
                    .map(|full_sun| &full_sun.record),
            );
            let band = estimate.relative_yield;
            let drawn = draw_in_band(
                &band,
                unit(seed as i32, season as i32, code_of(&planting.id)),
            );

            // the companions this crop grew beside, at every grade, through the one question the
            // pipeline already asks: does this rule concern these two plants, here, at this scale
            let mut companion_yield = 1.0;
            let mut suppression = 1.0;
            let mut companions: Vec<String> = Vec::new();
            let mut tried_here: Vec<String> = Vec::new();
            for rule in every_rule
                .iter()
                .filter(|rule| rule_applies_in_context(rule.core(), &context))
            {
                for task in &rule.core().scope().requires_management {
                    if !management_tasks.contains(task) {
                        management_tasks.push(task.clone());
                    }
                }
                match rule {
                    // grade A or B, the TypeScript's `measured`
                    CompanionRule::Scorable(measured) => {
                        companions.push(measured.id.clone());
                        if let Some(multiplier) = harvest_multiplier(measured) {
                            companion_yield *= multiplier;
                        }
                        suppression *= pest_suppression(rule, &rules.scorable, seed);
                    }
                    // a mechanism with no measured effect: a trial, which changes no number
                    CompanionRule::Experimental(mechanism) => tried_here.push(mechanism.id.clone()),
                    // grade D or E, the TypeScript's `untested`: a claim nobody has tested, a trial
                    // whose hidden truth acts (Decision Record 14.3)
                    CompanionRule::Folklore(untested) => {
                        tried_here.push(untested.id.clone());
                        if is_pest_kind(untested.kind) {
                            suppression *= pest_suppression(rule, &rules.scorable, seed);
                        } else if hidden_truth(untested, seed) {
                            // a true claim does to a harvest what the measured rule it borrows
                            // from does, its figure net of its competition, so it never does more
                            // than the most a rule that can lend does here
                            let lenders = rules
                                .scorable
                                .iter()
                                .filter(|peer| lends_to_a_harvest(peer));
                            if let Some(multiplier) =
                                measured_effect_like(untested, lenders).and_then(harvest_multiplier)
                            {
                                companion_yield *= multiplier;
                            }
                        }
                    }
                }
            }

            let crowding = crowding_of(plot, &crop.taxonomy.family, &family_of);
            let untreated = untreated_pressure(crowding.crowding, ratio);
            // `Math.max(0, Math.min(1, x))`, which keeps a NaN as `clamp` does
            let pressure = (untreated * suppression).clamp(0.0, 1.0);
            let drought_penalty = soil.drought_penalty;
            let realized = drawn
                * (1.0 - drought_penalty)
                * (1.0 - pest_yield_loss(pressure))
                * companion_yield;

            let parts = [
                Some(format!(
                    "{} of full yield: a random draw within the published range for {} shade",
                    approx_percent(realized),
                    percent(gate.light.cumulative_rsr),
                )),
                frost_cut_day.map(|day| {
                    format!(
                        "The harvest runs to day {} and the first fall frost came on day {}, which cut it short. The yield drawn still counts the whole harvest window, with nothing taken off for the days lost",
                        js_number(planting.harvest_end_day),
                        js_number(day),
                    )
                }),
                (pressure > 0.05)
                    .then(|| format!("Pests took {}", percent(pest_yield_loss(pressure)))),
                (drought_penalty > 0.02)
                    .then(|| format!("Water shortage took {}", percent(drought_penalty))),
                (companion_yield != 1.0).then(|| {
                    format!(
                        "The companion rules that applied multiplied the yield by {}",
                        to_fixed(companion_yield, 2),
                    )
                }),
                (suppression < 1.0).then(|| {
                    format!(
                        "A companion planting cut pest pressure to {} of the untreated level",
                        percent(suppression),
                    )
                }),
                standing.then(|| {
                    "This perennial stood in the bed from last season, so the rotation rule doesn't apply to it"
                        .to_owned()
                }),
            ];
            let explanation = parts.into_iter().flatten().collect::<Vec<_>>().join(". ");

            for rule_id in &tried_here {
                tried.push(TriedRule {
                    rule_id: rule_id.clone(),
                    bed_id: bed.id.clone(),
                    realized,
                });
            }
            outcomes.push(PlantingOutcome {
                band: Some(band),
                realized,
                pest_pressure: pressure,
                drought_penalty,
                companions,
                tried: tried_here,
                frost_cut_day,
                ..outcome_of(bed, planting, OutcomeKind::Harvested, explanation)
            });
        }
    }

    // over every planting planned, the ones that never reached the ground included: a bed the
    // ground, the climate or the soil refused counts as zero, the same as one the frost took. The
    // standing this feeds is a land equivalent ratio, counted per bed of ground, so ignoring a
    // rotation warning costs exactly what a frost costs
    let harvest_index = (!outcomes.is_empty()).then(|| {
        outcomes
            .iter()
            .fold(0.0, |total, outcome| total + outcome.realized)
            / outcomes.len() as f64
    });
    let energy = (!plot.arrays.is_empty()).then(|| {
        pv_energy_report(
            &year.site,
            &plot.arrays,
            &year.weather,
            &chain_options_for(&year.site, &year.weather, plot.ground_cover),
        )
    });
    let energy_kwh = energy.as_ref().map(|report| report.annual_ac_kwh);
    let energy_share = energy.as_ref().and_then(|report| {
        (report.reference.annual_ac_kwh_per_m2_land > 0.0).then_some(
            report.annual_ac_kwh_per_m2_land / report.reference.annual_ac_kwh_per_m2_land,
        )
    });

    // what it cost and what a year of it was worth, from `economy` and nothing else. The cost needs
    // an array and the value needs an array and a price, so each is `None` on its own terms: a
    // garden outside the United States has a build cost and no value unless a tariff was typed,
    // and one with no panels has neither. The jobs are there either way, because a rule that asks
    // for weekly work asks for it whether or not there's a panel on the plot
    let price = price_in_use(input.economy_inputs, input.retail_price);
    let build_cost_usd = energy
        .as_ref()
        .map(|report| build_cost_usd_band(report.nameplate_dc_kw));
    let installed_cost = energy
        .as_ref()
        .and_then(|_| typed_cost_of(input.economy_inputs));
    let value = energy.as_ref().and_then(|report| {
        price
            .as_ref()
            .map(|price| electricity_value(report.annual_ac_kwh, price))
    });
    let payback_years = payback_of(
        build_cost_usd.as_ref(),
        installed_cost.as_ref(),
        value,
        price.as_ref(),
    );
    let economy = SeasonEconomy {
        build_cost_usd,
        installed_cost,
        electricity_value: value,
        price,
        payback_years,
        management_tasks,
    };

    let records: Vec<SeasonRecord> = outcomes
        .iter()
        .filter(|outcome| REMEMBERED.contains(&outcome.kind))
        .map(|outcome| SeasonRecord {
            season,
            year: year.summary.year,
            bed_id: outcome.bed_id.clone(),
            crop_id: outcome.crop_id.clone(),
            harvested: outcome.kind == OutcomeKind::Harvested,
        })
        .collect();

    let advice = advise(&outcomes, &year.summary, plot, harvest_index, energy_kwh);
    SeasonResult {
        report: SeasonReport {
            season,
            year: year.summary.clone(),
            outcomes,
            harvest_index,
            energy_kwh,
            energy_share,
            advice,
            economy: Some(economy),
        },
        records,
        tried,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::{banded, interval, IntervalKind, UncertaintySource};

    #[test]
    fn the_common_name_is_the_first_parenthesized_group_that_isnt_empty() {
        assert_eq!(
            common_name("Plasmodiophora brassicae (clubroot)"),
            "clubroot"
        );
        assert_eq!(common_name("Sclerotium cepivorum (white rot)"), "white rot");
        assert_eq!(common_name("no group here"), "no group here");
        assert_eq!(common_name("an empty () then (this)"), "this");
        assert_eq!(common_name("nested ((inner) outer)"), "(inner");
        assert_eq!(common_name("never closed (at all"), "never closed (at all");
        assert_eq!(
            common_name("closed first) (then open"),
            "closed first) (then open"
        );
    }

    #[test]
    fn a_draw_spans_the_band_in_log_space_and_floors_a_zero_end() {
        let band = |lower: f64, upper: f64| {
            banded(
                interval(lower, upper),
                0.95,
                IntervalKind::Confidence,
                UncertaintySource::CropResponse,
                Vec::new(),
            )
        };
        assert_eq!(draw_in_band(&band(0.5, 2.0), 0.0), 0.5);
        assert!((draw_in_band(&band(0.5, 2.0), 0.5) - 1.0).abs() < 1e-15);
        // a band whose lower end is zero is drawn from the floor up, never at zero
        assert!((draw_in_band(&band(0.0, 1.0), 0.0) - LOG_FLOOR).abs() < 1e-18);
    }
}
