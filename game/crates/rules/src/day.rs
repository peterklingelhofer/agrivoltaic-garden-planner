//! A day of the garden, the planner's season run one real day at a time (DESIGN.md 4.2, Decision
//! Record 14).
//!
//! Ending a day runs, in order: the day's light, its heat, its water, then the night (a frost
//! takes a tender planting in the bed), the next morning's ripeness and the picking of anything
//! ripe whose harvest window has closed. The morning then sows what the accepted plan sows that
//! day, and says what needs the player. A morning that needs nothing is skipped, so a season is a
//! few dozen decisions.
//!
//! Each rule is the planner's: the degree-days are `gdd_day` on the crop's `ThermalRequirement`,
//! the frost is the day's minimum against `frost_hardy`, the harvest is `estimate_yield` on the
//! light gate's season light, drawn inside its band by `draw_in_band` on `unit(seed, season,
//! code_of(planting))` and cut by the drought penalty, all as `simulate_season` reads them, and a
//! sowing meets the season's rotation, climate and soil gates. Where the game simplifies the
//! planner: a frost takes a tender planting at any stage, and the harvest leaves out the season's
//! pest and companion terms, which wait for walk with the evidence mechanic of Decision Record
//! 14.3

use agv_agro::calendar::{frost_hardy, site_maturity_days};
use agv_agro::clock::day_label;
use agv_agro::laub::laub_curve;
use agv_agro::recommend::{DEFAULT_TARGET_YEAR, family_lookup};
use agv_agro::shade_response::estimate_yield;
use agv_agro::simulation::{
    approx_percent, code_of, draw_in_band, history_by_year, outcome_of, percent, refusal, unit,
};
use agv_agro::site::{DEFAULT_FROST_PERCENTILE, gdd_day};
use agv_agro::stages::{
    InteractionContext, climate_gate, crowding_yield_penalty, is_perennial, light_gate,
    rotation_violation, soil_water_stage, space_stage,
};
use agv_agro::types::{
    Crop, DtmReference, OutcomeKind, Planting, PlantingOutcome, PlantingScale, RotationConstraint,
};

use crate::boundary::close_season;
use crate::garden::{DAYS_PER_SEASON, GamePlanting, Garden};
use crate::light::daily_light;
use crate::plan::{Offer, sowing_of};
use crate::verbs::Outcome;
use crate::water::{Cover, Day, balance_day, balance_options, needs_water, sheltered_share};
use crate::weather::{DayLine, DayWeather};

/// What needs the player this morning
#[derive(Debug, Clone, PartialEq)]
pub enum Need {
    /// A planting is ripe, and its harvest window is open
    Harvest { bed: usize, planting: String },
    /// The bed's depletion has gone past its readily available water
    Water { bed: usize },
    /// Tonight falls to `low_c` and a planting in the bed doesn't tolerate frost. The measured year
    /// is known, so the game warns the day before
    Frost { bed: usize, low_c: f64 },
    /// The bed is empty and a crop on offer can be sown today. Raised once, on the first such
    /// morning after the bed came free
    Plant { bed: usize },
}

/// What happened since the last report
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A planting went in, `indoors` where it's started under cover
    Sown {
        bed: usize,
        planting: String,
        indoors: bool,
    },
    /// A planting raised under cover went into its bed
    SetOut {
        bed: usize,
        planting: String,
    },
    Watered {
        bed: usize,
        mm: f64,
    },
    /// A planting's season ended: harvested, frosted, refused, too dark or unripe
    Ended {
        bed: usize,
        outcome: Box<PlantingOutcome>,
    },
    RowMoved {
        x_m: f64,
    },
    PlanAccepted,
    /// A crop's first harvest in this garden earned its field guide card. It comes once, on the
    /// morning after that harvest, or with the next morning that needs the player when that one
    /// is quiet
    CardEarned {
        crop_id: String,
    },
}

/// The morning: the date, the day's weather and what needs the player
#[derive(Debug, Clone, PartialEq)]
pub struct DayReport {
    pub season: u32,
    /// The day of the season, 1 to 365
    pub day: u32,
    /// `day_label`, "Apr 9"
    pub date: String,
    pub weather: DayWeather,
    pub needs: Vec<Need>,
    /// What happened since the last report, in the order it happened, the skipped days' included
    pub events: Vec<Event>,
    /// The quiet days passed over to reach this morning, oldest first
    pub skipped: Vec<DayLine>,
}

/// How a planting came to be picked
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Picked {
    ByHand,
    /// Nobody picked it, and its harvest window closed on this day
    WindowClosed(u32),
    YearEnded,
}

/// A sowing that went in, or one the ground refused before it could, with the planting it would
/// have been
pub(crate) enum Sowing {
    Sown(GamePlanting),
    Refused(Planting, PlantingOutcome),
}

/// The day the catalog's maturity figure counts from: the setting out for a transplant figure and
/// the sowing otherwise, as `simulate_season` starts its maturity clock
fn clock_from(crop: &Crop, planting: &GamePlanting) -> u32 {
    if crop
        .thermal
        .is_some_and(|thermal| thermal.dtm_reference == DtmReference::Transplant)
    {
        planting.set_out_day
    } else {
        planting.sown_day
    }
}

/// Ends the day, and every quiet day after it, up to a morning that needs the player or the end of
/// the season
pub(crate) fn end_day(garden: &mut Garden) -> Outcome {
    garden.between_seasons = false;
    let mut events = Vec::new();
    let mut skipped = Vec::new();
    loop {
        close_day(garden, &mut events);
        if garden.day >= DAYS_PER_SEASON {
            return Outcome::Season(Box::new(close_season(garden, events, skipped)));
        }
        garden.day += 1;
        open_day(garden, &mut events);
        garden.needs = needs_of(garden);
        if !garden.needs.is_empty() {
            return Outcome::Day(report(garden, events, skipped));
        }
        skipped.push(garden.weather.line(garden.day));
    }
}

/// The morning's report
pub(crate) fn report(garden: &Garden, events: Vec<Event>, skipped: Vec<DayLine>) -> DayReport {
    DayReport {
        season: garden.season,
        day: garden.day,
        date: day_label(f64::from(garden.day)),
        weather: garden.weather.day(garden.day),
        needs: garden.needs.clone(),
        events,
        skipped,
    }
}

/// The rest of the day: its light, heat and water, then the night after it, the next morning's
/// ripeness and the picking of what nobody picked by the end of its window
fn close_day(garden: &mut Garden, events: &mut Vec<Event>) {
    let day = garden.day;
    light(garden, day);
    heat(garden, day);
    water(garden, day);
    if day < DAYS_PER_SEASON {
        frost(garden, day + 1, events);
        ripen(garden, day + 1);
        pick_at_window_end(garden, day, events);
    }
}

/// The day's light on each planting in a bed, summed
fn light(garden: &mut Garden, day: u32) {
    let Garden { beds, weather, .. } = garden;
    for bed in beds {
        let today = daily_light(&weather.open_dli, &weather.months, &bed.light, day);
        if let Some(planting) = bed
            .standing_mut()
            .filter(|planting| planting.in_ground(day))
        {
            planting.light_mol_m2 += today;
        }
    }
}

/// The day's degree-days on each planting whose maturity clock has started. A seedling under
/// cover is given the outdoor day, since the record holds no temperature indoors
fn heat(garden: &mut Garden, day: u32) {
    let Garden {
        beds,
        weather,
        library,
        ..
    } = garden;
    let index = day.saturating_sub(1) as usize;
    let (Some(&low), Some(&high)) = (
        weather.temperature.min_c.get(index),
        weather.temperature.max_c.get(index),
    ) else {
        return;
    };
    for bed in beds {
        let Some(planting) = bed.standing_mut() else {
            continue;
        };
        let Some(crop) = library.crop(&planting.planting.crop_id) else {
            continue;
        };
        let Some(thermal) = crop.thermal else {
            continue;
        };
        if clock_from(crop, planting) <= day {
            planting.gdd += gdd_day(
                f64::from(low),
                f64::from(high),
                thermal.gdd_base_c,
                thermal.gdd_upper_cutoff_c,
            );
        }
    }
}

/// The day's balance day for each bed, with this morning's water. A bed that needed water this
/// morning and got none leaves its planting thirsty
fn water(garden: &mut Garden, day: u32) {
    let index = day.saturating_sub(1) as usize;
    let Garden {
        beds,
        weather,
        library,
        row,
        needs,
        ..
    } = garden;
    let Some(daily) = weather.daily.get(index) else {
        return;
    };
    let rain_mm = weather.rain_mm.get(index).copied().unwrap_or(0.0);
    for (bed_index, bed) in beds.iter_mut().enumerate() {
        let unanswered = needs.contains(&Need::Water { bed: bed_index });
        let cover = match bed
            .standing_mut()
            .filter(|planting| planting.in_ground(day))
        {
            Some(planting) => {
                planting.thirsty |= unanswered;
                library.crop(&planting.planting.crop_id).map(|crop| Cover {
                    crop,
                    sow_day: planting.planting.sow_day,
                    harvest_end_day: planting.planting.harvest_end_day,
                })
            }
            None => None,
        };
        let balance = balance_day(
            &Day {
                weather: daily,
                method: weather.method,
                monthly_rsr: &bed.light.monthly_rsr,
                rain_mm,
                sheltered: sheltered_share(&bed.footprint, &row.footprint),
                irrigation_mm: bed.watered_mm,
            },
            cover,
        );
        bed.water.push(balance);
        bed.watered_mm = 0.0;
    }
}

/// The night before `morning`: at or below the year's frost threshold, as the year's own frost
/// curve counts a frost, every planting in a bed that doesn't tolerate frost is lost
fn frost(garden: &mut Garden, morning: u32, events: &mut Vec<Event>) {
    let Some(low_c) = garden.weather.low_c(morning) else {
        return;
    };
    let anchors = garden.anchors();
    if low_c > anchors.threshold_c {
        return;
    }
    for index in 0..garden.beds.len() {
        let Some(planting) = garden.beds[index].standing() else {
            continue;
        };
        if !planting.in_ground(morning - 1) {
            continue;
        }
        let Some(crop) = garden.library.crop(&planting.planting.crop_id) else {
            continue;
        };
        if frost_hardy(crop, anchors.threshold_c) || anchors.frost_free {
            continue;
        }
        let explanation = format!(
            "The night before {} fell to {:.1} °C, and {} doesn't tolerate frost",
            day_label(f64::from(morning)),
            low_c,
            crop.label(),
        );
        let outcome = outcome_of(
            &garden.planner_bed(index, true),
            &planting.planting,
            OutcomeKind::Frosted,
            explanation,
        );
        end(garden, index, outcome, morning, events);
    }
}

/// Whether a planting's heat is in: its degree-days for a crop with a thermal figure, and
/// `site_maturity_days` calendar days for one without, which is none
fn heat_is_in(garden: &Garden, crop: &Crop, planting: &GamePlanting, day: u32) -> bool {
    match crop.thermal {
        Some(thermal) => planting.gdd >= thermal.gdd_to_maturity,
        None => {
            let days = day.saturating_sub(clock_from(crop, planting));
            let needed =
                site_maturity_days(crop, &garden.year.site, garden.anchors().frost_free_days);
            f64::from(days) >= needed
        }
    }
}

/// A planting is ripe on the morning its heat is in and its harvest window has opened
fn ripen(garden: &mut Garden, morning: u32) {
    for index in 0..garden.beds.len() {
        let Some(planting) = garden.beds[index].standing() else {
            continue;
        };
        if planting.ready || !planting.in_ground(morning) {
            continue;
        }
        let Some(crop) = garden.library.crop(&planting.planting.crop_id) else {
            continue;
        };
        let ripe = heat_is_in(garden, crop, planting, morning)
            && f64::from(morning) >= planting.planting.harvest_start_day;
        if ripe && let Some(planting) = garden.beds[index].standing_mut() {
            planting.ready = true;
        }
    }
}

/// A ripe planting nobody picked by the last day of its harvest window is picked then, with a
/// note, and no penalty yet
fn pick_at_window_end(garden: &mut Garden, day: u32, events: &mut Vec<Event>) {
    for index in 0..garden.beds.len() {
        let due = garden.beds[index].standing().is_some_and(|planting| {
            planting.ready && planting.planting.harvest_end_day <= f64::from(day)
        });
        if due {
            let outcome = harvest(garden, index, Picked::WindowClosed(day));
            end(garden, index, outcome, day + 1, events);
        }
    }
}

/// A planting's season ends with this outcome, and its bed comes free on `free_on`
pub(crate) fn end(
    garden: &mut Garden,
    index: usize,
    outcome: PlantingOutcome,
    free_on: u32,
    events: &mut Vec<Event>,
) {
    let day = garden.day;
    let bed = &mut garden.beds[index];
    if let Some(planting) = bed.standing_mut() {
        planting.outcome = Some(outcome.clone());
        planting.ended_on = Some(day);
        bed.free_since = free_on;
        events.push(Event::Ended {
            bed: index,
            outcome: Box::new(outcome),
        });
    }
}

/// The morning: yesterday's first harvests earn their cards, seedlings go out and the accepted
/// plan sows
fn open_day(garden: &mut Garden, events: &mut Vec<Event>) {
    let morning = garden.day;
    for crop_id in garden.first_harvested_on(morning - 1) {
        events.push(Event::CardEarned { crop_id });
    }
    for (index, bed) in garden.beds.iter().enumerate() {
        if let Some(planting) = bed
            .standing()
            .filter(|planting| planting.set_out_day == morning && planting.sown_day < morning)
        {
            events.push(Event::SetOut {
                bed: index,
                planting: planting.planting.id.clone(),
            });
        }
    }
    sow_the_plan(garden, events);
}

/// The accepted plan's sowings for this morning: in each empty bed, the first untried offer whose
/// window is open today, earliest sowing day first. A sowing the ground refuses is recorded as the
/// season records a refused planting, and the next offer is tried
pub(crate) fn sow_the_plan(garden: &mut Garden, events: &mut Vec<Event>) {
    if !garden.accepted {
        return;
    }
    let day = garden.day;
    for index in 0..garden.beds.len().min(garden.plan.beds.len()) {
        while garden.beds[index].is_empty() {
            let bed = &garden.beds[index];
            let Some(offer) = garden.plan.beds[index]
                .offers
                .iter()
                .filter(|offer| !bed.tried.contains(&offer.crop_id))
                .filter(|offer| offer.sows_on(f64::from(day)))
                .min_by(|a, b| a.sow_day.total_cmp(&b.sow_day))
                .cloned()
            else {
                break;
            };
            garden.beds[index].tried.push(offer.crop_id.clone());
            match sow(garden, index, &offer, day) {
                Ok(Sowing::Sown(planting)) => record_sowing(garden, index, planting, events),
                Ok(Sowing::Refused(planting, outcome)) => {
                    let planting = GamePlanting {
                        planting,
                        sown_day: day,
                        set_out_day: day,
                        gdd: 0.0,
                        ready: false,
                        light_mol_m2: 0.0,
                        thirsty: false,
                        outcome: Some(outcome.clone()),
                        ended_on: Some(day),
                    };
                    garden.beds[index].plantings.push(planting);
                    events.push(Event::Ended {
                        bed: index,
                        outcome: Box::new(outcome),
                    });
                }
                Err(_) => {}
            }
        }
    }
}

/// A sowing goes into its bed
pub(crate) fn record_sowing(
    garden: &mut Garden,
    index: usize,
    planting: GamePlanting,
    events: &mut Vec<Event>,
) {
    events.push(Event::Sown {
        bed: index,
        planting: planting.planting.id.clone(),
        indoors: planting.set_out_day > planting.sown_day,
    });
    garden.beds[index].plantings.push(planting);
}

/// A sowing of an offer on `day` in a bed: the planting the calendar gives it, put through the
/// season's first three gates. The ground can refuse it (rotation, with a perennial that stood in
/// the bed last season left standing, as `simulate_season` rules), the year's climate can, and
/// the bed's soil can. `Err` where the day or the bed won't take it at all
pub(crate) fn sow(
    garden: &Garden,
    index: usize,
    offer: &Offer,
    day: u32,
) -> Result<Sowing, String> {
    let bed = &garden.beds[index];
    let crop = garden
        .library
        .crop(&offer.crop_id)
        .ok_or_else(|| format!("{} isn't in the catalog", offer.label))?;
    let planting = sowing_of(
        offer,
        crop,
        &bed.id,
        bed.footprint.area(),
        std::slice::from_ref(&garden.row.array),
        day,
    )?;
    let planner_bed = garden.planner_bed(index, true);
    let year = &garden.year;
    let refused = |kind, explanation| {
        let outcome = outcome_of(&planner_bed, &planting, kind, explanation);
        Ok(Sowing::Refused(planting.clone(), outcome))
    };
    if let Some(violation) = rotation_refusal(garden, index, crop) {
        return refused(OutcomeKind::Refused, refusal(violation));
    }
    let climate = climate_gate(crop, &year.site, DEFAULT_FROST_PERCENTILE);
    if !climate.passed {
        return refused(
            OutcomeKind::Climate,
            climate.limiting.map_or_else(
                || "The climate here is outside this crop's range".to_owned(),
                |limiting| limiting.explanation,
            ),
        );
    }
    let soil = soil_water_stage(crop, &planner_bed, &year.site);
    if !soil.passed {
        return refused(
            OutcomeKind::Soil,
            soil.limiting.map_or_else(
                || "This bed's soil is outside this crop's tolerated range".to_owned(),
                |limiting| limiting.explanation,
            ),
        );
    }
    let set_out_day = day + offer.raising_days.max(0.0).round() as u32;
    Ok(Sowing::Sown(GamePlanting {
        planting,
        sown_day: day,
        set_out_day,
        gdd: 0.0,
        ready: false,
        light_mol_m2: 0.0,
        thirsty: false,
        outcome: None,
        ended_on: None,
    }))
}

/// The rotation constraint the ground refuses a crop by in this bed this season, on the real
/// history, `None` where the ground takes it. A perennial that stood in the bed last season is
/// still standing, and rotation is a rule about what follows a crop, so it's left standing, as
/// `simulate_season` rules. The plan offers nothing this refuses, and a sowing meets it as its
/// first gate
pub(crate) fn rotation_refusal<'g>(
    garden: &'g Garden,
    index: usize,
    crop: &Crop,
) -> Option<&'g RotationConstraint> {
    let history = history_by_year(&garden.history, &garden.beds[index].id, garden.season);
    let standing = is_perennial(crop)
        && garden
            .season
            .checked_sub(1)
            .and_then(|last| history.get(&last))
            .is_some_and(|ids| ids.contains(&crop.id));
    if standing {
        return None;
    }
    let family_of = family_lookup(&garden.library.crops);
    let context = InteractionContext {
        candidate: crop,
        selected: &[],
        history_by_year: &history,
        family_of: &family_of,
        koppen_code: &garden.year.site.koppen_code,
        scale: PlantingScale::Bed,
        functional_groups: &garden.library.companions.functional_groups,
    };
    rotation_violation(&context, &garden.library.companions.rotation)
}

/// The harvest of the planting standing in a bed, as `simulate_season` reaps one: the light gate
/// on the bed's light for the year can still find it too dark, and otherwise `estimate_yield` on
/// the gate's season light, crowded as the space stage reads the bed, gives the band the draw
/// lands in. A planting that went thirsty reads its bed as unirrigated, so the planner's drought
/// penalty for an unirrigated bed cuts it, and one watered whenever it needed water costs nothing,
/// as an irrigated bed costs nothing in the planner
pub(crate) fn harvest(garden: &Garden, index: usize, picked: Picked) -> PlantingOutcome {
    let bed = &garden.beds[index];
    let Some(standing) = bed.standing() else {
        unreachable!("only a standing planting is harvested")
    };
    let planting = &standing.planting;
    let year = &garden.year;
    let planner_bed = garden.planner_bed(index, !standing.thirsty);
    let Some(crop) = garden.library.crop(&planting.crop_id) else {
        unreachable!("a planting's crop comes from the garden's catalog")
    };
    let gate = light_gate(crop, &bed.light, &year.site, DEFAULT_FROST_PERCENTILE);
    if !gate.passed {
        return outcome_of(
            &planner_bed,
            planting,
            OutcomeKind::TooDark,
            gate.limiting.map_or_else(
                || "Light in this bed is below this crop's minimum".to_owned(),
                |limiting| limiting.explanation,
            ),
        );
    }
    let space = space_stage(
        crop,
        &planner_bed,
        std::slice::from_ref(&garden.row.array),
        DEFAULT_TARGET_YEAR,
    );
    let estimate = estimate_yield(
        &crop.id,
        &bed.id,
        &laub_curve(crop.laub_group, crop.laub_group_note.as_deref()),
        gate.light.cumulative_rsr,
        crowding_yield_penalty(space.crowding_index),
        year.site.water_limitation.limited,
        &[],
    );
    let band = estimate.relative_yield;
    let drawn = draw_in_band(
        &band,
        unit(
            garden.seed as i32,
            garden.season as i32,
            code_of(&planting.id),
        ),
    );
    let drought_penalty = soil_water_stage(crop, &planner_bed, &year.site).drought_penalty;
    let realized = drawn * (1.0 - drought_penalty);
    let parts = [
        Some(format!(
            "{} of full yield: a random draw within the published range for {} shade",
            approx_percent(realized),
            percent(gate.light.cumulative_rsr),
        )),
        match picked {
            Picked::ByHand => None,
            Picked::WindowClosed(day) => Some(format!(
                "Nobody picked it, so it was picked when its harvest window closed on {}",
                day_label(f64::from(day)),
            )),
            Picked::YearEnded => {
                Some("Nobody picked it, so it was picked when the year ended".to_owned())
            }
        },
        (drought_penalty > 0.0).then(|| {
            format!(
                "It went without water its bed needed, so it counts as unirrigated, and water shortage took {}",
                percent(drought_penalty),
            )
        }),
    ];
    PlantingOutcome {
        band: Some(band),
        realized,
        drought_penalty,
        ..outcome_of(
            &planner_bed,
            planting,
            OutcomeKind::Harvested,
            parts.into_iter().flatten().collect::<Vec<_>>().join(". "),
        )
    }
}

/// A planting still standing when the year ends without its heat in, or still under cover
pub(crate) fn unripe(garden: &Garden, index: usize) -> PlantingOutcome {
    let bed = &garden.beds[index];
    let Some(standing) = bed.standing() else {
        unreachable!("only a standing planting is unripe")
    };
    let crop = garden.library.crop(&standing.planting.crop_id);
    let label = crop.map_or(standing.planting.crop_id.as_str(), Crop::label);
    let explanation = match crop.and_then(|crop| crop.thermal) {
        _ if !standing.in_ground(DAYS_PER_SEASON) => {
            format!("{label} was still under cover when the year ended")
        }
        Some(thermal) if standing.gdd < thermal.gdd_to_maturity => format!(
            "{label} hadn't ripened when the year ended: it had {:.0} of the {:.0} degree-days it needs",
            standing.gdd, thermal.gdd_to_maturity,
        ),
        _ => format!("{label} hadn't reached its harvest window when the year ended"),
    };
    outcome_of(
        &garden.planner_bed(index, true),
        &standing.planting,
        OutcomeKind::Unripe,
        explanation,
    )
}

/// This morning's needs, bed by bed
pub(crate) fn needs_of(garden: &Garden) -> Vec<Need> {
    let day = garden.day;
    let anchors = garden.anchors();
    let tonight = if day < DAYS_PER_SEASON {
        garden.weather.low_c(day + 1)
    } else {
        None
    };
    let mut needs = Vec::new();
    for (index, bed) in garden.beds.iter().enumerate() {
        let Some(planting) = bed.standing() else {
            if plant_due(garden, index) {
                needs.push(Need::Plant { bed: index });
            }
            continue;
        };
        if !planting.in_ground(day) {
            continue;
        }
        let crop = garden.library.crop(&planting.planting.crop_id);
        if planting.ready {
            needs.push(Need::Harvest {
                bed: index,
                planting: planting.planting.id.clone(),
            });
        }
        if bed.irrigated()
            && bed.watered_mm == 0.0
            && needs_water(&bed.water, &balance_options(&bed.soil, crop))
        {
            needs.push(Need::Water { bed: index });
        }
        let tender =
            crop.is_some_and(|crop| !frost_hardy(crop, anchors.threshold_c) && !anchors.frost_free);
        if let Some(low_c) = tonight.filter(|&low| tender && low <= anchors.threshold_c) {
            needs.push(Need::Frost { bed: index, low_c });
        }
    }
    needs
}

/// Whether an empty bed's Plant need is due: the plan isn't going to sow it, and this is the first
/// morning since the bed came free that a crop on offer can be sown
fn plant_due(garden: &Garden, index: usize) -> bool {
    let bed = &garden.beds[index];
    let Some(plan) = garden.plan.beds.get(index) else {
        return false;
    };
    let day = f64::from(garden.day);
    let pending = garden.accepted
        && plan
            .offers
            .iter()
            .any(|offer| !bed.tried.contains(&offer.crop_id) && offer.latest >= day);
    if pending {
        return false;
    }
    let from = f64::from(bed.free_since);
    let first = plan
        .offers
        .iter()
        .filter(|offer| offer.latest >= from)
        .map(|offer| offer.earliest.max(from))
        .min_by(f64::total_cmp);
    first == Some(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agv_agro::simulation::{
        SeasonInput, default_economy_inputs, pest_yield_loss, simulate_season,
    };
    use agv_agro::types::{SeasonRecord, partition_companion_rules};

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    /// The plan's offer of a crop for a bed
    fn offer(garden: &Garden, bed: usize, crop_id: &str) -> Offer {
        garden.plan.beds[bed]
            .offers
            .iter()
            .find(|offer| offer.crop_id == crop_id)
            .cloned()
            .unwrap_or_else(|| panic!("{crop_id} is on offer for bed {bed}"))
    }

    /// A crop on offer sown in a bed on `day`, the garden moved to that morning
    fn sow_on(garden: &mut Garden, bed: usize, crop_id: &str, day: u32) {
        let offer = offer(garden, bed, crop_id);
        garden.day = day;
        garden.between_seasons = false;
        match sow(garden, bed, &offer, day) {
            Ok(Sowing::Sown(planting)) => garden.beds[bed].plantings.push(planting),
            Ok(Sowing::Refused(_, outcome)) => panic!("refused: {}", outcome.explanation),
            Err(reason) => panic!("{reason}"),
        }
    }

    fn set_temperatures(garden: &mut Garden, day: u32, low: f32, high: f32) {
        let index = (day - 1) as usize;
        garden.weather.temperature.min_c[index] = low;
        garden.weather.temperature.max_c[index] = high;
    }

    #[test]
    fn a_cool_day_adds_no_degree_days() {
        let mut garden = garden();
        // basil counts from base 10 C with a 30 C cutoff
        sow_on(&mut garden, 0, "basil", 130);
        set_temperatures(&mut garden, 130, 2.0, 9.0);
        heat(&mut garden, 130);
        assert_eq!(
            garden.beds[0].standing().map(|planting| planting.gdd),
            Some(0.0)
        );
        // a warm day adds its mean above the base, the high held at the cutoff
        set_temperatures(&mut garden, 131, 20.0, 36.0);
        heat(&mut garden, 131);
        assert_eq!(
            garden.beds[0].standing().map(|planting| planting.gdd),
            Some(15.0)
        );
    }

    #[test]
    fn a_frost_takes_a_tender_planting_in_the_bed_and_spares_a_hardy_one() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "basil", 130);
        sow_on(&mut garden, 2, "arugula", 130);
        let mut events = Vec::new();
        // the night before day 131 at exactly 0 C, the threshold the year's frost curve counts
        set_temperatures(&mut garden, 131, 0.0, 12.0);
        frost(&mut garden, 131, &mut events);
        let basil = garden.beds[0].plantings[0]
            .outcome
            .as_ref()
            .map(|outcome| outcome.kind);
        assert_eq!(basil, Some(OutcomeKind::Frosted));
        assert!(
            garden.beds[2].standing().is_some(),
            "arugula is frost-hardy"
        );
        assert_eq!(garden.beds[0].free_since, 131);
        assert!(matches!(events.as_slice(), [Event::Ended { bed: 0, .. }]));
    }

    #[test]
    fn a_frost_spares_a_seedling_still_under_cover_and_a_mild_night_spares_everything() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "basil", 130);
        let mut events = Vec::new();
        set_temperatures(&mut garden, 131, 0.5, 12.0);
        frost(&mut garden, 131, &mut events);
        assert!(garden.beds[0].standing().is_some());
        garden.beds[0].plantings[0].set_out_day = 140;
        set_temperatures(&mut garden, 131, -3.0, 8.0);
        frost(&mut garden, 131, &mut events);
        assert!(garden.beds[0].standing().is_some());
        assert!(events.is_empty());
    }

    #[test]
    fn the_morning_before_a_frost_night_warns_of_it_over_a_tender_planting() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "basil", 130);
        sow_on(&mut garden, 2, "arugula", 130);
        set_temperatures(&mut garden, 131, -1.5, 9.0);
        let needs = needs_of(&garden);
        assert!(needs.contains(&Need::Frost {
            bed: 0,
            low_c: -1.5
        }));
        assert!(
            !needs
                .iter()
                .any(|need| matches!(need, Need::Frost { bed: 2, .. }))
        );
    }

    #[test]
    fn the_harvest_draw_is_the_seasons_for_the_same_seed_and_planting() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        garden.beds[0].plantings[0].ready = true;
        let game = harvest(&garden, 0, Picked::ByHand);

        // the season mode on a plot holding that planting alone, under the same light and year
        let mut plot = garden.planner_plot();
        plot.beds.retain(|bed| bed.id == "bed-1");
        let companions = &garden.library.companions;
        let rules = partition_companion_rules(&companions.rules);
        let result = simulate_season(&SeasonInput {
            site: &garden.place.site,
            year: &garden.year,
            plot: &plot,
            bed_light: std::slice::from_ref(&garden.beds[0].light),
            catalog: &garden.library.crops,
            rules: &rules,
            rotation: &companions.rotation,
            history: &[],
            season: garden.season,
            seed: garden.seed,
            frost_percentile: DEFAULT_FROST_PERCENTILE,
            retail_price: None,
            economy_inputs: &default_economy_inputs(),
            functional_groups: &companions.functional_groups,
        });
        let season = &result.report.outcomes[0];
        assert_eq!(season.kind, OutcomeKind::Harvested);
        assert_eq!(season.planting_id, game.planting_id);
        assert_eq!(game.band, season.band);
        let band = season.band.as_ref().expect("a harvested planting's band");
        let draw = unit(
            garden.seed as i32,
            garden.season as i32,
            code_of(&game.planting_id),
        );
        assert_eq!(game.realized, draw_in_band(band, draw));
        assert_eq!(game.drought_penalty, 0.0);
        // the season's harvest is the same draw with its pest term on it, which the game leaves
        // to walk, and no companion rule reaches a bed of one crop
        assert!(season.companions.is_empty());
        assert_eq!(
            season.realized,
            game.realized * (1.0 - pest_yield_loss(season.pest_pressure))
        );
    }

    #[test]
    fn a_thirsty_planting_pays_the_planners_drought_penalty() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "basil", 130);
        garden.beds[0].plantings[0].ready = true;
        let watered = harvest(&garden, 0, Picked::ByHand);
        garden.beds[0].plantings[0].thirsty = true;
        let thirsty = harvest(&garden, 0, Picked::ByHand);
        // basil draws little of its water before it stresses, p 0.3, so it's drought-sensitive
        assert!(thirsty.drought_penalty > 0.0);
        assert_eq!(watered.drought_penalty, 0.0);
        assert_eq!(
            thirsty.realized,
            watered.realized * (1.0 - thirsty.drought_penalty)
        );
    }

    #[test]
    fn a_bed_below_the_crops_floor_in_a_month_it_grows_is_too_dark_at_harvest() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        garden.beds[0].plantings[0].ready = true;
        garden.beds[0].light.monthly_mean_dli_mol_m2_day = [1.0; 12];
        let outcome = harvest(&garden, 0, Picked::ByHand);
        assert_eq!(outcome.kind, OutcomeKind::TooDark);
        assert_eq!(outcome.realized, 0.0);
        assert!(outcome.band.is_none());
    }

    #[test]
    fn a_year_too_cool_for_a_crop_refuses_its_sowing() {
        let mut garden = garden();
        garden.year.site.season_gdd.base_4c = 10.0;
        garden.year.site.season_gdd.base_10c = 10.0;
        let basil = offer(&garden, 0, "basil");
        match sow(&garden, 0, &basil, 130) {
            Ok(Sowing::Refused(_, outcome)) => assert_eq!(outcome.kind, OutcomeKind::Climate),
            _ => panic!("the year's climate gate refuses basil"),
        }
    }

    #[test]
    fn the_ground_refuses_a_family_grown_in_the_bed_too_recently() {
        let mut garden = garden();
        garden.season = 2;
        garden.history.push(SeasonRecord {
            season: 1,
            year: Some(2022),
            bed_id: "bed-1".to_owned(),
            crop_id: "arugula".to_owned(),
            harvested: true,
        });
        let arugula = offer(&garden, 0, "arugula");
        match sow(&garden, 0, &arugula, 99) {
            Ok(Sowing::Refused(_, outcome)) => assert_eq!(outcome.kind, OutcomeKind::Refused),
            _ => panic!("the ground remembers arugula's family"),
        }
        // the next bed's ground remembers nothing
        assert!(matches!(sow(&garden, 1, &arugula, 99), Ok(Sowing::Sown(_))));
    }

    #[test]
    fn a_planting_unripe_when_the_year_ends_says_how_far_it_got() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "barley", 140);
        garden.beds[0].plantings[0].gdd = 300.0;
        let outcome = unripe(&garden, 0);
        assert_eq!(outcome.kind, OutcomeKind::Unripe);
        assert!(outcome.explanation.contains("300 of the 900 degree-days"));
    }

    #[test]
    fn a_ripe_planting_nobody_picks_is_picked_when_its_window_closes() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        garden.beds[0].plantings[0].ready = true;
        let end_day = garden.beds[0].plantings[0].planting.harvest_end_day as u32;
        let mut events = Vec::new();
        pick_at_window_end(&mut garden, end_day - 1, &mut events);
        assert!(garden.beds[0].standing().is_some());
        pick_at_window_end(&mut garden, end_day, &mut events);
        let outcome = garden.beds[0].plantings[0]
            .outcome
            .as_ref()
            .expect("picked");
        assert_eq!(outcome.kind, OutcomeKind::Harvested);
        assert!(outcome.explanation.contains("Nobody picked it"));
        assert_eq!(garden.beds[0].free_since, end_day + 1);
    }

    #[test]
    fn a_seedling_started_indoors_holds_its_bed_and_goes_out_after_its_raising_days() {
        let mut garden = garden();
        // basil started indoors, 42 days under cover before it goes into the bed
        let mut indoors = offer(&garden, 0, "basil");
        indoors.method = agv_agro::calendar::PlantingMethod::StartIndoors;
        indoors.raising_days = 42.0;
        garden.day = 130;
        garden.between_seasons = false;
        let Ok(Sowing::Sown(planting)) = sow(&garden, 0, &indoors, 130) else {
            panic!("basil goes in under cover");
        };
        assert_eq!((planting.sown_day, planting.set_out_day), (130, 172));
        let mut events = Vec::new();
        record_sowing(&mut garden, 0, planting, &mut events);
        assert!(matches!(
            events.as_slice(),
            [Event::Sown { indoors: true, .. }]
        ));
        // under cover it holds the bed, needs no water and meets no frost
        assert!(!garden.beds[0].is_empty());
        set_temperatures(&mut garden, 131, -2.0, 8.0);
        assert!(
            needs_of(&garden)
                .iter()
                .all(|need| !matches!(need, Need::Frost { bed: 0, .. }))
        );
        frost(&mut garden, 131, &mut events);
        assert!(garden.beds[0].standing().is_some());
        // it goes into the bed on the morning its raising days end
        garden.day = 172;
        events.clear();
        open_day(&mut garden, &mut events);
        assert!(matches!(events.as_slice(), [Event::SetOut { bed: 0, .. }]));
        assert!(garden.beds[0].plantings[0].in_ground(172));
    }

    #[test]
    fn an_empty_bed_asks_to_be_planted_once_a_stretch() {
        let mut garden = garden();
        // the plan isn't accepted, so nothing sows the beds: the first morning an offer can be sown
        // asks, and the next doesn't
        let first = garden.plan.beds[0]
            .offers
            .iter()
            .map(|offer| offer.earliest)
            .min_by(f64::total_cmp)
            .expect("offers") as u32;
        garden.between_seasons = false;
        garden.day = first;
        assert!(needs_of(&garden).contains(&Need::Plant { bed: 0 }));
        garden.day = first + 1;
        assert!(!needs_of(&garden).contains(&Need::Plant { bed: 0 }));
        // accepted, the plan will sow it, so nothing asks
        garden.day = first;
        garden.accepted = true;
        assert!(!needs_of(&garden).contains(&Need::Plant { bed: 0 }));
    }
}
