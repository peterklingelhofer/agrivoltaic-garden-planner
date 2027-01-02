//! A day of the garden, the planner's season run one real day at a time (DESIGN.md 4.2, Decision
//! Record 14).
//!
//! Ending a day runs, in order: the day's light, its heat, its water, then the night (a frost
//! takes a tender planting in the bed), the next morning's ripeness and the picking of anything
//! ripe whose harvest window has closed. The morning then sows what the accepted plan sows that
//! day, and says what needs the player. A morning that needs nothing the player can do is skipped,
//! so a season is a few dozen decisions: a bed that wants water the barrel doesn't hold stops no
//! morning, since only rain can answer it.
//!
//! A perennial is picked once a season and stands on in its bed into the next, where `winter`
//! meets it on the first morning with the year's hardiness and chill gates and gives it the year's
//! picking window. The catalog holds no years to first bearing, so a perennial bears from its
//! first window.
//!
//! Each rule is the planner's: the degree-days are `gdd_day` on the crop's `ThermalRequirement`,
//! the frost is the day's minimum against `frost_hardy`, the harvest is `estimate_yield` on the
//! light gate's season light, drawn inside its band by `draw_in_band` on `unit(seed, season,
//! code_of(planting))` and cut by the drought penalty and the pests, all as `simulate_season` reads
//! them, and a sowing meets the season's rotation, climate and soil gates. The pests' pressure is
//! the season's figure for a planting: the share of the garden's green area in its family, over
//! every planting that has gone into the beds this season by the day it's picked, times the year's
//! degree-days over the typical year's, cut by the companion rules about pests that its bed meets.
//! Every companion rule pairs two crops in one bed and a bed here holds one at a time, so no rule
//! meets a planting yet, and the companions' term on the harvest itself, private to
//! `simulate_season`, is left out for the same reason. Where the game simplifies the planner: a
//! frost takes a tender planting at any stage.
//!
//! A harvest's weight is the game's own (`kilograms`): the planner's share of the full-sun crop
//! times the crop's published full-sun yield, drawn inside its range, over the bed's area

use agv_agro::calendar::{crop_calendar, frost_hardy, site_maturity_days};
use agv_agro::clock::day_label;
use agv_agro::laub::laub_curve;
use agv_agro::recommend::{DEFAULT_TARGET_YEAR, family_lookup};
use agv_agro::shade_response::estimate_yield;
use agv_agro::simulation::{
    REMEMBERED, approx_percent, code_of, crowding_of, draw_in_band, heat_ratio, history_by_year,
    outcome_of, percent, pest_suppression, pest_yield_loss, refusal, unit, untreated_pressure,
};
use agv_agro::site::{DEFAULT_FROST_PERCENTILE, gdd_day};
use agv_agro::stages::{
    InteractionContext, chill_gate, climate_gate, crowding_yield_penalty, hardiness_gate,
    is_perennial, light_gate, rotation_violation, rule_applies_in_context, soil_water_stage,
    space_stage,
};
use agv_agro::types::{
    CompanionRule, Crop, DtmReference, GardenPlot, LimitingFactor, OutcomeKind, Planting,
    PlantingOutcome, PlantingScale, RotationConstraint, partition_companion_rules,
};

use crate::boundary::{PestLoss, close_season};
use crate::garden::{DAYS_PER_SEASON, GameBed, GamePlanting, Garden};
use crate::labor;
use crate::light::daily_light;
use crate::plan::{Offer, harvest_days_from, next_sowing, sowing_of};
use crate::verbs::{Outcome, Verb};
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
    /// A planting's season ended: harvested, frosted, refused, too dark or unripe. `kg` is a
    /// harvest's weight, `GamePlanting::kg`, and `None` for any other end
    Ended {
        bed: usize,
        outcome: Box<PlantingOutcome>,
        kg: Option<f64>,
    },
    RowMoved {
        x_m: f64,
    },
    /// The row was lengthened or shortened between seasons, to `columns` module columns
    RowResized {
        columns: u32,
    },
    /// The bed's offer of this crop moved to the front of its plan, so it sows first
    OfferChosen {
        bed_id: String,
        crop_id: String,
    },
    /// The plant standing in the bed was dug up between seasons, so the bed is free from the
    /// season's first day
    DugUp {
        bed_id: String,
        crop_id: String,
    },
    /// Drip went on the bed between seasons, `on`, or came off it
    Drip {
        bed: usize,
        on: bool,
    },
    /// A new bed was built between seasons, `bed` its index in `Garden::beds`
    BedBuilt {
        bed: usize,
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

/// The pressure above which a harvest's explanation says what the pests took, `simulate_season`'s
pub(crate) const PESTS_SAID_ABOVE: f64 = 0.05;

/// Added to a planting's code for the third integer of its full-sun draw, so where its crop's
/// full-sun yield falls is drawn apart from where its share falls in the band, which
/// `unit(seed, season, code_of(planting))` draws
const FULL_SUN_DRAW: i32 = 1;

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
/// the sowing otherwise, as `simulate_season` starts its maturity clock, and the season's first
/// morning for a perennial that stood on from an earlier season
fn clock_from(crop: &Crop, planting: &GamePlanting) -> u32 {
    if planting.seasons_stood > 0 {
        1
    } else if crop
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
        if garden.needs.iter().any(|need| stops_the_day(garden, need)) {
            return Outcome::Day(report(garden, events, skipped));
        }
        skipped.push(garden.weather.line(garden.day));
    }
}

/// Whether a need stops the days for the player: any need but water the barrel doesn't hold, which
/// nothing the player does can answer until rain fills it. The bed still wants water, and its
/// planting goes thirsty at the day's close
fn stops_the_day(garden: &Garden, need: &Need) -> bool {
    match need {
        Need::Water { bed } => garden.barrel.liters >= garden.watering(*bed).1,
        Need::Harvest { .. } | Need::Frost { .. } | Need::Plant { .. } => true,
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

/// The day's balance day for each bed, with this morning's water, and the day's rain on the row
/// into the barrel. A bed that needed water this morning and got none leaves its planting thirsty
fn water(garden: &mut Garden, day: u32) {
    let index = day.saturating_sub(1) as usize;
    let Garden {
        beds,
        weather,
        library,
        row,
        needs,
        barrel,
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
    barrel.catch(row.footprint.area(), rain_mm);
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
            let needed = site_maturity_days(crop, &garden.year.site, DEFAULT_FROST_PERCENTILE);
            f64::from(days) >= needed
        }
    }
}

/// A planting is ripe on the morning its heat is in and its harvest window has opened. A perennial
/// bears once a season, so once this season's harvest of it is over it isn't ripe again until the
/// next
fn ripen(garden: &mut Garden, morning: u32) {
    for index in 0..garden.beds.len() {
        let Some(planting) = garden.beds[index].standing() else {
            continue;
        };
        if planting.ready || !planting.in_ground(morning) || garden.beds[index].harvest_over() {
            continue;
        }
        let Some(crop) = garden.library.crop(&planting.planting.crop_id) else {
            continue;
        };
        // a perennial bears from the first window to open after it's set out: one set out inside
        // its window, which the planner dates from the sowing, has no crop in it yet and waits
        // for the next season's
        let window_opened_later = planting.seasons_stood > 0
            || f64::from(planting.set_out_day) < planting.planting.harvest_start_day;
        let ripe = heat_is_in(garden, crop, planting, morning)
            && f64::from(morning) >= planting.planting.harvest_start_day
            && (!is_perennial(crop) || window_opened_later);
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
            pick(garden, index, Picked::WindowClosed(day), day + 1, events);
        }
    }
}

/// The planting standing in a bed is picked: its harvest ends its season. An annual's bed comes
/// free on `free_on`, and a perennial stands on in it to bear again next season. A pick nobody made
/// by hand, at the window's close or the year's end, is the garden's own work and costs a harvest's
/// minutes, and `apply` counts a pick by hand
pub(crate) fn pick(
    garden: &mut Garden,
    index: usize,
    picked: Picked,
    free_on: u32,
    events: &mut Vec<Event>,
) {
    let outcome = harvest(garden, index, picked);
    if picked != Picked::ByHand {
        garden.labor_minutes += labor::minutes(&Verb::Harvest { bed: index });
    }
    let perennial = garden.beds[index]
        .standing()
        .and_then(|planting| garden.library.crop(&planting.planting.crop_id))
        .is_some_and(is_perennial);
    if perennial {
        stand_on(garden, index, outcome, events);
    } else {
        end(garden, index, outcome, free_on, events);
    }
}

/// A perennial's season ends with this outcome, and the plant stands on in its bed: the season's
/// record of it ends, and the plant goes on behind it under the same id, not ripe, its bed still
/// its own
fn stand_on(garden: &mut Garden, index: usize, outcome: PlantingOutcome, events: &mut Vec<Event>) {
    let bed = &garden.beds[index];
    let (Some(plant), free_since) = (bed.standing().cloned(), bed.free_since) else {
        return;
    };
    end(garden, index, outcome, free_since, events);
    garden.beds[index].plantings.push(GamePlanting {
        ready: false,
        ..plant
    });
}

/// A season's first morning for each perennial standing on from the last. It has stood one more
/// season, its heat, light and thirst count again from today, and its picking window is this
/// year's: the catalog's harvest calendar on the year's own frost dates, from the calendar code
/// that dated its first season. Then the winter meets it, through two of the climate gate's own
/// gates on the year's site. A cold past the crop's hardiness ends it and frees its bed, and a
/// winter short of its chill leaves it standing with nothing to bear this season. Each comes with
/// the gate's own sentence, as an event of this morning
pub(crate) fn winter(garden: &mut Garden, events: &mut Vec<Event>) {
    for index in 0..garden.beds.len() {
        let Some(crop) = garden.beds[index]
            .standing()
            .and_then(|planting| garden.library.crop(&planting.planting.crop_id))
        else {
            continue;
        };
        let site = &garden.year.site;
        let calendar = crop_calendar(
            crop,
            site,
            &garden.beds[index].light,
            DEFAULT_FROST_PERCENTILE,
        );
        // standing in the bed from this morning, as a sowing on the first day of the year
        let (start, end_day) = harvest_days_from(crop, &calendar, 1.0, 1.0);
        let cold = hardiness_gate(crop, site).limiting;
        let short = chill_gate(crop, site).limiting;
        let Some(planting) = garden.beds[index].standing_mut() else {
            continue;
        };
        planting.seasons_stood += 1;
        planting.gdd = 0.0;
        planting.ready = false;
        planting.light_mol_m2 = 0.0;
        planting.thirsty = false;
        planting.planting.harvest_start_day = start;
        planting.planting.harvest_end_day = end_day;
        let refused = |garden: &Garden, limiting: LimitingFactor| {
            let planting = &garden.beds[index].standing()?.planting;
            Some(outcome_of(
                &garden.planner_bed(index, true),
                planting,
                OutcomeKind::Climate,
                limiting.explanation,
            ))
        };
        if let Some(outcome) = cold.and_then(|limiting| refused(garden, limiting)) {
            let today = garden.day;
            end(garden, index, outcome, today, events);
        } else if let Some(outcome) = short.and_then(|limiting| refused(garden, limiting)) {
            stand_on(garden, index, outcome, events);
        }
    }
}

/// A planting's season ends with this outcome, and its bed comes free on `free_on`. A harvest is
/// weighed as it ends (`kilograms`)
pub(crate) fn end(
    garden: &mut Garden,
    index: usize,
    outcome: PlantingOutcome,
    free_on: u32,
    events: &mut Vec<Event>,
) {
    let day = garden.day;
    let kg = kilograms(garden, index, &outcome);
    let bed = &mut garden.beds[index];
    if let Some(planting) = bed.standing_mut() {
        planting.outcome = Some(outcome.clone());
        planting.ended_on = Some(day);
        planting.kg = kg;
        bed.free_since = free_on;
        events.push(Event::Ended {
            bed: index,
            outcome: Box::new(outcome),
            kg,
        });
    }
}

/// The morning: yesterday's first harvests earn their cards, seedlings go out, the accepted plan
/// sows and drip waters the beds it's on that want water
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
    drip(garden, events);
}

/// The morning's drip: each bed on drip that wants water this morning is given its watering from
/// the barrel, which lands in today's balance as the water verb's does and costs no labor. A
/// barrel short of a bed's water leaves the bed wanting it, and an empty barrel leaves its
/// planting thirsty like any bed's
fn drip(garden: &mut Garden, events: &mut Vec<Event>) {
    if !garden.beds.iter().any(GameBed::drip) {
        return;
    }
    for need in needs_of(garden) {
        let Need::Water { bed } = need else {
            continue;
        };
        if !garden.beds[bed].drip() {
            continue;
        }
        let (mm, liters) = garden.watering(bed);
        if garden.barrel.draw(liters) {
            garden.beds[bed].watered_mm = mm;
            events.push(Event::Watered { bed, mm });
        }
    }
}

/// The accepted plan's sowings for this morning: in each empty bed, the first untried offer whose
/// window is open today, earliest sowing day first, a perennial only where the player chose it. A
/// first offer the player chose goes before them: until it's tried or its window closes, the bed
/// waits for it. A sowing the ground refuses is recorded as the season records a refused planting,
/// and the next offer is tried. Each sowing that goes in costs a planting's minutes, and a refused
/// one costs nothing
pub(crate) fn sow_the_plan(garden: &mut Garden, events: &mut Vec<Event>) {
    if !garden.accepted {
        return;
    }
    let day = garden.day;
    let today = f64::from(day);
    for index in 0..garden.beds.len().min(garden.plan.beds.len()) {
        while garden.beds[index].is_empty() {
            let plan = &garden.plan.beds[index];
            let tried = &garden.beds[index].tried;
            let Some(offer) = next_sowing(&garden.library, plan, tried, today).cloned() else {
                break;
            };
            garden.beds[index].tried.push(offer.crop_id.clone());
            match sow(garden, index, &offer, day) {
                Ok(Sowing::Sown(planting)) => {
                    garden.labor_minutes += labor::minutes(&Verb::Plant {
                        bed: index,
                        crop_id: offer.crop_id.clone(),
                    });
                    record_sowing(garden, index, planting, events);
                }
                Ok(Sowing::Refused(planting, outcome)) => {
                    let planting = GamePlanting {
                        planting,
                        sown_day: day,
                        set_out_day: day,
                        seasons_stood: 0,
                        gdd: 0.0,
                        ready: false,
                        light_mol_m2: 0.0,
                        thirsty: false,
                        outcome: Some(outcome.clone()),
                        ended_on: Some(day),
                        kg: None,
                    };
                    garden.beds[index].plantings.push(planting);
                    events.push(Event::Ended {
                        bed: index,
                        outcome: Box::new(outcome),
                        kg: None,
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
        seasons_stood: 0,
        gdd: 0.0,
        ready: false,
        light_mol_m2: 0.0,
        thirsty: false,
        outcome: None,
        ended_on: None,
        kg: None,
    }))
}

/// The rotation constraint the ground refuses a crop by in this bed this season, on the real
/// history, `None` where the ground takes it. The plan offers nothing this refuses, and a sowing
/// meets it as its first gate. A perennial standing on is never sown again, so rotation never asks
/// about it. The exemption here is `simulate_season`'s, which reads a perennial whose crop stood in
/// the bed last season as still standing, so the plan and a sowing read the history as the season
/// does
pub(crate) fn rotation_refusal<'g>(
    garden: &'g Garden,
    index: usize,
    crop: &Crop,
) -> Option<&'g RotationConstraint> {
    in_bed(garden, index, crop, &[], |context| {
        let standing = is_perennial(crop)
            && garden
                .season
                .checked_sub(1)
                .and_then(|last| context.history_by_year.get(&last))
                .is_some_and(|ids| ids.contains(&crop.id));
        if standing {
            None
        } else {
            rotation_violation(context, &garden.library.companions.rotation)
        }
    })
}

/// What the season's interaction stage reads of a crop in a bed this season: the crops beside it,
/// the bed's real history, the catalog's families, the year's climate and a bed's scale
fn in_bed<T>(
    garden: &Garden,
    index: usize,
    crop: &Crop,
    beside: &[&Crop],
    ask: impl FnOnce(&InteractionContext<'_>) -> T,
) -> T {
    let history = history_by_year(&garden.history, &garden.beds[index].id, garden.season);
    let family_of = family_lookup(&garden.library.crops);
    ask(&InteractionContext {
        candidate: crop,
        selected: beside,
        history_by_year: &history,
        family_of: &family_of,
        koppen_code: &garden.year.site.koppen_code,
        scale: PlantingScale::Bed,
        functional_groups: &garden.library.companions.functional_groups,
    })
}

/// Whether a planting that ended this way stood in its bed, for the ground to remember and the
/// pests to find: the model's `REMEMBERED` kinds, and a crop found too dark. The planner leaves
/// that crop out before the season, and here the light is read at the pick, once it has stood there
pub(crate) fn stood(kind: OutcomeKind) -> bool {
    kind == OutcomeKind::TooDark || REMEMBERED.contains(&kind)
}

/// The garden as the season's plot so far: each bed holding the plantings that went into it this
/// season, standing or ended, as the planner's plot holds a bed's plantings for a season. A sowing
/// the ground refused never went in, so what stands and what `stood` are the ones held
fn season_plot(garden: &Garden) -> GardenPlot {
    let mut plot = garden.planner_plot();
    for (bed, held) in garden.beds.iter().zip(&mut plot.beds) {
        held.plantings = bed
            .plantings
            .iter()
            .filter(|planting| {
                planting
                    .outcome
                    .as_ref()
                    .is_none_or(|outcome| stood(outcome.kind))
            })
            .map(|planting| planting.planting.clone())
            .collect();
    }
    plot
}

/// The pests on a planting standing in a bed, as `simulate_season` reads them for a planting, with
/// the cut the companion rules made. The pressure on a bed nothing treats is `untreated_pressure`
/// of the share of the garden's green area in the crop's family, `crowding_of` over the season's
/// plot so far, and of the year's degree-days above 10 C over the typical year's, `heat_ratio`.
/// Each companion rule about pests that the bed meets cuts it by `pest_suppression`, and the
/// pressure is at most 1. A rule pairs two crops in one bed, and a bed here holds one at a time, so
/// no rule meets it and the cut is 1
fn pests(garden: &Garden, index: usize, crop: &Crop, planting: &Planting) -> (f64, f64) {
    let family_of = family_lookup(&garden.library.crops);
    let crowding = crowding_of(&season_plot(garden), &crop.taxonomy.family, &family_of);
    let untreated = untreated_pressure(
        crowding.crowding,
        heat_ratio(&garden.year.site, &garden.place.site),
    );
    // the crops standing beside it in its bed, as the season reads a bed's other plantings
    let beside: Vec<&Crop> = garden
        .planner_bed(index, true)
        .plantings
        .iter()
        .filter(|other| other.id != planting.id)
        .filter_map(|other| garden.library.crop(&other.crop_id))
        .collect();
    let rules = partition_companion_rules(&garden.library.companions.rules);
    let suppression = in_bed(garden, index, crop, &beside, |context| {
        // every grade in the season's order, which sets the order of the product
        rules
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
            .filter(|rule| rule_applies_in_context(rule.core(), context))
            .map(|rule| pest_suppression(&rule, &rules.scorable, garden.seed))
            .product::<f64>()
    });
    ((untreated * suppression).clamp(0.0, 1.0), suppression)
}

/// The harvest of the planting standing in a bed, as `simulate_season` reaps one: the light gate
/// on the bed's light for the year can still find it too dark, and otherwise `estimate_yield` on
/// the gate's season light, crowded as the space stage reads the bed, gives the band the draw
/// lands in. A planting that went thirsty reads its bed as unirrigated, so the planner's drought
/// penalty for an unirrigated bed cuts it, and one watered whenever it needed water costs nothing,
/// as an irrigated bed costs nothing in the planner. The pests then take the season's share at
/// the pressure `pests` reads, and the explanation says so in the season's words, with the
/// planner's note that the pest and water-shortage figures it gives are its own estimates
/// (`estimates_note`)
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
                || "Light at this crop's height is below its minimum".to_owned(),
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
        crop.full_sun_yield
            .as_ref()
            .map(|full_sun| &full_sun.record),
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
    let (pressure, suppression) = pests(garden, index, crop, planting);
    let pest_loss = pest_yield_loss(pressure);
    let realized = drawn * (1.0 - drought_penalty) * (1.0 - pest_loss);
    let pests_said = pressure > PESTS_SAID_ABOVE;
    let water_said = drought_penalty > 0.0;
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
        pests_said.then(|| format!("Pests took {}", percent(pest_loss))),
        water_said.then(|| {
            format!(
                "It went without water its bed needed, so it counts as unirrigated, and water shortage took {}",
                percent(drought_penalty),
            )
        }),
        (suppression < 1.0).then(|| {
            format!(
                "A companion planting cut pest pressure to {} of the untreated level",
                percent(suppression),
            )
        }),
        estimates_note(pests_said, water_said).map(str::to_owned),
    ];
    PlantingOutcome {
        band: Some(band),
        realized,
        pest_pressure: pressure,
        drought_penalty,
        ..outcome_of(
            &planner_bed,
            planting,
            OutcomeKind::Harvested,
            parts.into_iter().flatten().collect::<Vec<_>>().join(". "),
        )
    }
}

/// A harvest's weight in kilograms: its share of full yield, times the crop's full-sun yield in
/// kg/m² a season, times the bed's area. The full-sun yield is drawn between the lowest and the
/// highest published figure on `unit(seed, season, code_of(planting) + 1)`, evenly, a design
/// choice: the record gives the figures' range and nothing of where a garden falls inside it.
/// `None` for an end that brought in no harvest, and for a crop with no full-sun yield on record
pub(crate) fn kilograms(garden: &Garden, index: usize, outcome: &PlantingOutcome) -> Option<f64> {
    if outcome.kind != OutcomeKind::Harvested {
        return None;
    }
    let range = garden
        .library
        .crop(&outcome.crop_id)?
        .full_sun_yield
        .as_ref()?
        .record
        .value();
    let draw = unit(
        garden.seed as i32,
        garden.season as i32,
        code_of(&outcome.planting_id).wrapping_add(FULL_SUN_DRAW),
    );
    let kg_per_m2 = range.lower + (range.upper - range.lower) * draw;
    Some(outcome.realized * kg_per_m2 * garden.beds[index].footprint.area())
}

/// The planner's note on the two figures a harvest's explanation can give that no published
/// source has, what the pests took and what water shortage took: one note where it gives both,
/// in the words of the planner's seasons panel, and that figure's own note where it gives one.
/// `None` where it gives neither
fn estimates_note(pests: bool, water: bool) -> Option<&'static str> {
    match (pests, water) {
        (true, true) => Some(
            "The pest and water-shortage figures are the planner's own estimates, since no published figure exists",
        ),
        (true, false) => Some(PestLoss::NOTE),
        (false, true) => Some(
            "The water-shortage figure is the planner's own estimate, since no published figure exists",
        ),
        (false, false) => None,
    }
}

/// An annual still standing when the year ends without its heat in, or still under cover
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
        && plan.offers.iter().any(|offer| {
            !bed.tried.contains(&offer.crop_id)
                && offer.latest >= day
                && plan.sows(&garden.library, offer)
        });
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
        SeasonInput, SeasonResult, default_economy_inputs, simulate_season,
    };
    use agv_agro::types::{BedLight, ByPercentile, HardinessRating, SeasonGdd, SeasonRecord};

    use crate::boundary::SeasonBoundary;
    use crate::verbs::{Verb, apply, legal_verbs};

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    /// The same season at every frost risk, for a test that doesn't turn on one
    fn season_at_every_level(base_4c: f64, base_10c: f64) -> ByPercentile<SeasonGdd> {
        let season = SeasonGdd { base_4c, base_10c };
        ByPercentile {
            p10: season,
            p20: season,
            p30: season,
            p40: season,
            p50: season,
        }
    }

    /// The ranking's offer of a crop for a bed, wherever the plan's draw put the crop
    fn offer(garden: &Garden, bed: usize, crop_id: &str) -> Offer {
        crate::plan::offer_for(garden, bed, crop_id)
            .unwrap_or_else(|| panic!("the ranking passes {crop_id} for bed {bed}"))
    }

    /// A crop the ranking passes sown in a bed on `day`, the garden moved to that morning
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

    /// The season mode on the season's plot so far, each bed under its light for the year
    fn season_of(garden: &Garden) -> SeasonResult {
        let plot = season_plot(garden);
        let lights: Vec<BedLight> = garden.beds.iter().map(|bed| bed.light.clone()).collect();
        let companions = &garden.library.companions;
        let rules = partition_companion_rules(&companions.rules);
        simulate_season(&SeasonInput {
            site: &garden.place.site,
            year: &garden.year,
            plot: &plot,
            bed_light: &lights,
            catalog: &garden.library.crops,
            rules: &rules,
            rotation: &companions.rotation,
            history: &garden.history,
            season: garden.season,
            seed: garden.seed,
            frost_percentile: DEFAULT_FROST_PERCENTILE,
            retail_price: None,
            economy_inputs: &default_economy_inputs(),
            functional_groups: &companions.functional_groups,
        })
    }

    #[test]
    fn the_harvest_is_the_seasons_for_the_same_seed_planting_and_garden() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        garden.beds[0].plantings[0].ready = true;
        // alone in the garden, then beside basil, of another family, in the open bed, then with
        // kale picked from bed 2, which the season still holds
        let alone = (harvest(&garden, 0, Picked::ByHand), season_of(&garden));
        sow_on(&mut garden, 2, "basil", 130);
        let beside = (harvest(&garden, 0, Picked::ByHand), season_of(&garden));
        sow_on(&mut garden, 1, "kale", 99);
        let kale = harvest(&garden, 1, Picked::ByHand);
        end(&mut garden, 1, kale, 131, &mut Vec::new());
        let after = (harvest(&garden, 0, Picked::ByHand), season_of(&garden));
        for (game, result) in [&alone, &beside, &after] {
            let season = result
                .report
                .outcomes
                .iter()
                .find(|outcome| outcome.planting_id == game.planting_id)
                .expect("the season reaps the same planting");
            assert_eq!(season.kind, OutcomeKind::Harvested);
            assert_eq!(game.band, season.band);
            assert_eq!(game.drought_penalty, 0.0);
            // the same draw cut by the same pests, with nothing put back
            assert_eq!(game.pest_pressure, season.pest_pressure);
            assert_eq!(game.realized, season.realized);
            // said in the season's words, then the planner's note on the figure, and no companion
            // rule reaches a bed of one crop
            assert!(
                game.explanation.starts_with(&season.explanation),
                "{} | {}",
                game.explanation,
                season.explanation
            );
            assert!(game.explanation.ends_with(PestLoss::NOTE));
            assert!(season.companions.is_empty() && season.tried.is_empty());
            assert!(!game.explanation.contains("A companion planting"));
        }
        // alone, the bed is all the garden's green area, and the year's degree-days over the
        // typical year's, 1.04 in 2022, take the pressure to its ceiling
        let (alone, _) = alone;
        assert_eq!(alone.pest_pressure, 1.0);
        assert!(alone.explanation.contains("Pests took 40%"));
        let band = alone.band.as_ref().expect("a harvested planting's band");
        let draw = unit(
            garden.seed as i32,
            garden.season as i32,
            code_of(&alone.planting_id),
        );
        assert_eq!(alone.realized, draw_in_band(band, draw) * 0.6);
        // beside basil it's half of it, and with the kale picked two thirds
        let ratio = heat_ratio(&garden.year.site, &garden.place.site);
        let (beside, _) = beside;
        assert_eq!(beside.pest_pressure, 0.5 * ratio);
        assert!(beside.realized > alone.realized);
        let (after, _) = after;
        assert!((after.pest_pressure - 2.0 / 3.0 * ratio).abs() < 1e-12);
    }

    #[test]
    fn no_companion_rule_meets_a_bed_of_one_crop() {
        // every rule pairs a crop with another in its bed, so with nothing beside it none of the
        // corpus's rules, at any grade, reaches any crop in the catalog, and nothing cuts the
        // pests' pressure
        let garden = garden();
        let rules = &garden.library.companions.rules;
        assert_eq!((garden.library.crops.len(), rules.len()), (264, 31));
        for crop in &garden.library.crops {
            in_bed(&garden, 0, crop, &[], |context| {
                let met: Vec<&str> = rules
                    .iter()
                    .filter(|rule| rule_applies_in_context(rule.core(), context))
                    .map(|rule| rule.core().id())
                    .collect();
                assert!(met.is_empty(), "{} alone meets {met:?}", crop.id);
            });
        }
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
        // the same draw and the same pests, and the water's share off it too
        assert_eq!(thirsty.pest_pressure, watered.pest_pressure);
        let cut = watered.realized * (1.0 - thirsty.drought_penalty);
        assert!((thirsty.realized - cut).abs() < 1e-15, "{thirsty:?}");
    }

    #[test]
    fn a_harvest_weighs_its_share_of_the_crops_full_sun_yield_over_its_bed() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        garden.beds[0].plantings[0].ready = true;
        // with no full-sun yield on record, a harvest has its share and no weight
        crate::worth::full_sun_for_every_crop(&mut garden, None);
        let outcome = harvest(&garden, 0, Picked::ByHand);
        assert_eq!(outcome.kind, OutcomeKind::Harvested);
        assert_eq!(kilograms(&garden, 0, &outcome), None);
        // with one of 2 to 4 kg/m² a season, the draw lands inside it, apart from the band's draw
        crate::worth::full_sun_for_every_crop(&mut garden, Some((2.0, 4.0)));
        let code = code_of(&outcome.planting_id);
        let (seed, season) = (garden.seed as i32, garden.season as i32);
        let draw = unit(seed, season, code + 1);
        assert_ne!(draw, unit(seed, season, code));
        let footprint = garden.beds[0].footprint;
        assert_eq!((footprint.width, footprint.length), (3.0, 1.2));
        let kg = outcome.realized * (2.0 + (4.0 - 2.0) * draw) * (3.0 * 1.2);
        assert_eq!(kilograms(&garden, 0, &outcome), Some(kg));
        assert!(kg > 0.0 && kg < outcome.realized * 4.0 * 3.6, "{kg}");
        // picked by hand, the planting keeps its weight, its end carries it and the season's
        // kilograms count it
        let Outcome::Day(report) = apply(&mut garden, Verb::Harvest { bed: 0 }) else {
            panic!("picking is a daily verb");
        };
        assert_eq!(
            report.events,
            [Event::Ended {
                bed: 0,
                outcome: Box::new(outcome.clone()),
                kg: Some(kg),
            }]
        );
        assert_eq!(garden.beds[0].plantings[0].kg, Some(kg));
        assert_eq!(garden.harvest_kg(), Some(kg));
        // an end that brings in no harvest weighs nothing
        for kind in [
            OutcomeKind::Frosted,
            OutcomeKind::Unripe,
            OutcomeKind::TooDark,
            OutcomeKind::Refused,
        ] {
            let ended = PlantingOutcome {
                kind,
                ..outcome.clone()
            };
            assert_eq!(kilograms(&garden, 0, &ended), None, "{kind:?}");
        }
    }

    #[test]
    fn a_harvest_declares_its_pest_and_water_shortage_figures_in_one_note_or_its_one_figure() {
        // basil alone in the garden, so the pests take their share, watered and then thirsty
        let mut garden = garden();
        sow_on(&mut garden, 0, "basil", 130);
        garden.beds[0].plantings[0].ready = true;
        let pests = harvest(&garden, 0, Picked::ByHand);
        let took = |outcome: &PlantingOutcome| percent(pest_yield_loss(outcome.pest_pressure));
        assert!(
            pests.explanation.ends_with(&format!(
                ". Pests took {}. The pest figure is the planner's own estimate, since no \
                 published figure exists",
                took(&pests)
            )),
            "{}",
            pests.explanation
        );
        garden.beds[0].plantings[0].thirsty = true;
        let both = harvest(&garden, 0, Picked::ByHand);
        assert!(
            both.explanation.ends_with(&format!(
                ". Pests took {}. It went without water its bed needed, so it counts as \
                 unirrigated, and water shortage took {}. The pest and water-shortage figures \
                 are the planner's own estimates, since no published figure exists",
                took(&both),
                percent(both.drought_penalty)
            )),
            "{}",
            both.explanation
        );
        // against a typical year with far more heat, the pests' pressure falls under the 0.05
        // above which the season says what they took, so only the water shortage is said, with
        // its own note
        let base_4c = garden.place.site.season_gdd.p20.base_4c;
        garden.place.site.season_gdd = season_at_every_level(base_4c, 1.0e6);
        let water = harvest(&garden, 0, Picked::ByHand);
        assert!(water.pest_pressure <= PESTS_SAID_ABOVE);
        assert!(
            water.explanation.ends_with(&format!(
                "shade. It went without water its bed needed, so it counts as unirrigated, and \
                 water shortage took {}. The water-shortage figure is the planner's own estimate, \
                 since no published figure exists",
                percent(water.drought_penalty)
            )),
            "{}",
            water.explanation
        );
        // and watered, it gives neither figure and no note
        garden.beds[0].plantings[0].thirsty = false;
        let neither = harvest(&garden, 0, Picked::ByHand);
        assert!(
            neither.explanation.ends_with(" shade"),
            "{}",
            neither.explanation
        );
    }

    #[test]
    fn a_perennial_chosen_first_holds_its_bed_and_the_plans_annuals_go_in_if_the_bed_comes_free() {
        // bed 1 is offered endive, salsify and strawberry, and the strawberry chosen first stands
        // in it to the season's close, so the annuals never go in
        let standing = crate::plan::a_perennial_standing();
        let bed_one: Vec<&str> = standing
            .history
            .iter()
            .filter(|record| record.bed_id == "bed-1")
            .map(|record| record.crop_id.as_str())
            .collect();
        assert_eq!(bed_one, ["strawberry"]);
        // in a year whose winter falls past its cold limit, the climate refuses it on its sowing
        // day, so the bed is free, and the plan sows one of the annuals as its window opens
        let mut garden = garden();
        let offered: Vec<&str> = garden.plan.beds[0]
            .offers
            .iter()
            .map(|offer| offer.crop_id.as_str())
            .collect();
        assert_eq!(offered, ["endive", "salsify", "strawberry"]);
        for rating in &mut garden.year.site.hardiness {
            if let HardinessRating::Usda2023 {
                extreme_min_temp_c, ..
            } = rating
            {
                *extreme_min_temp_c = -60.0;
            }
        }
        apply(
            &mut garden,
            Verb::ChooseOffer {
                bed: 0,
                crop_id: "strawberry".to_owned(),
            },
        );
        apply(&mut garden, Verb::AcceptPlan);
        while garden.beds[0].is_empty() {
            assert_eq!(garden.season, 1, "nothing went into bed 1 in season 1");
            apply(&mut garden, Verb::EndDay);
        }
        let ended: Vec<(&str, Option<OutcomeKind>)> = garden.beds[0]
            .plantings
            .iter()
            .map(|planting| {
                let kind = planting.outcome.as_ref().map(|outcome| outcome.kind);
                (planting.planting.crop_id.as_str(), kind)
            })
            .collect();
        assert!(
            matches!(
                ended.as_slice(),
                [
                    ("strawberry", Some(OutcomeKind::Climate)),
                    ("endive" | "salsify", None)
                ]
            ),
            "{ended:?}"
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
        // it stood in the bed all the same, so the ground remembers it
        let boundary = next_season(&mut garden);
        assert_eq!(boundary.report.outcomes, [outcome]);
        let kept: Vec<_> = garden
            .history
            .iter()
            .map(|record| (record.crop_id.as_str(), record.harvested))
            .collect();
        assert_eq!(kept, [("arugula", false)]);
    }

    #[test]
    fn a_year_too_cool_for_a_crop_refuses_its_sowing() {
        let mut garden = garden();
        garden.year.site.season_gdd = season_at_every_level(10.0, 10.0);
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
        // the garden's own pick costs a harvest's minutes
        assert_eq!(garden.labor_minutes, crate::labor::HARVEST_MINUTES);
    }

    /// A month in the bed's balance of full cover drawing 6 mm a day with no rain, past any bed's
    /// readily available water
    fn dry_spell(garden: &mut Garden, bed: usize) {
        let dry = agv_agro::water::BalanceDay {
            et0_mm: 6.0,
            rainfall_mm: 0.0,
            irrigation_mm: 0.0,
            kcb: 1.0,
            canopy_cover_fraction: 1.0,
        };
        garden.beds[bed].water.extend(vec![dry; 30]);
    }

    #[test]
    fn drip_waters_its_bed_from_the_barrel_with_no_labor_until_the_barrel_runs_short() {
        let mut garden = garden();
        // arugula in bed 1 on drip and in bed 2 watered by hand, each a dry month in
        for bed in [0, 1] {
            sow_on(&mut garden, bed, "arugula", 130);
            dry_spell(&mut garden, bed);
        }
        garden.beds[0].irrigation =
            crate::garden::irrigation_of(agv_agro::types::IrrigationMethod::Drip);
        assert!(garden.beds[0].drip() && !garden.beds[1].drip());
        let needs = needs_of(&garden);
        assert!(needs.contains(&Need::Water { bed: 0 }) && needs.contains(&Need::Water { bed: 1 }));
        // the morning's drip gives bed 1 its water from the barrel, and bed 2 none
        let (mm, liters) = garden.watering(0);
        let mut events = Vec::new();
        drip(&mut garden, &mut events);
        assert_eq!(events, [Event::Watered { bed: 0, mm }]);
        assert_eq!(garden.beds[0].watered_mm, mm);
        assert!((garden.barrel.liters - (crate::barrel::CAPACITY_L - liters)).abs() < 1e-9);
        assert_eq!(garden.labor_minutes, 0.0);
        let needs = needs_of(&garden);
        assert!(
            !needs.contains(&Need::Water { bed: 0 }) && needs.contains(&Need::Water { bed: 1 })
        );
        // a barrel a liter short gives nothing, and the planting goes thirsty at the day's close
        garden.beds[0].watered_mm = 0.0;
        garden.barrel.liters = liters - 1.0;
        let mut events = Vec::new();
        drip(&mut garden, &mut events);
        assert!(events.is_empty());
        assert_eq!(garden.barrel.liters, liters - 1.0);
        garden.needs = needs_of(&garden);
        assert!(garden.needs.contains(&Need::Water { bed: 0 }));
        water(&mut garden, 130);
        assert!(garden.beds[0].plantings[0].thirsty);
    }

    #[test]
    fn a_bed_wanting_water_the_barrel_doesnt_hold_stops_no_morning() {
        let mut garden = garden();
        apply(&mut garden, Verb::AcceptPlan);
        let bed = loop {
            if let Some(bed) = garden.needs.iter().find_map(|need| match need {
                Need::Water { bed } => Some(*bed),
                _ => None,
            }) {
                break bed;
            }
            assert_eq!(garden.season, 1, "the first season ran out first");
            apply(&mut garden, Verb::EndDay);
        };
        let thirsty = Need::Water { bed };
        assert!(stops_the_day(&garden, &thirsty));
        // a liter short of the bed's water, nothing the player does answers it
        garden.barrel.liters = garden.watering(bed).1 - 1.0;
        assert!(!stops_the_day(&garden, &thirsty));
        assert_eq!(garden.status_word(bed), "thirsty");
        for need in [
            Need::Plant { bed },
            Need::Frost { bed, low_c: -2.0 },
            Need::Harvest {
                bed,
                planting: String::new(),
            },
        ] {
            assert!(stops_the_day(&garden, &need), "{need:?}");
        }
    }

    #[test]
    fn a_days_rain_on_the_row_fills_the_barrel_by_the_rows_area() {
        let mut garden = garden();
        garden.barrel.liters = 0.0;
        garden.weather.rain_mm[0] = 10.0;
        garden.weather.rain_mm[1] = 0.0;
        water(&mut garden, 1);
        let row = garden.row.footprint.area();
        let caught = row * 10.0 * crate::barrel::RUNOFF_COEFFICIENT;
        assert!((garden.barrel.liters - caught).abs() < 1e-9);
        // the row covers about 21.7 m² seen from above, so 10 mm brings about 206 L
        assert_eq!(garden.barrel.liters.round(), 206.0);
        // a dry day brings nothing
        water(&mut garden, 2);
        assert!((garden.barrel.liters - caught).abs() < 1e-9);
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

    /// A perennial the ranking passes, sown in bed 1 on its calendar's sowing day
    fn perennial_in_bed_one(garden: &mut Garden, crop_id: &str) {
        let sow_day = offer(garden, 0, crop_id).sow_day as u32;
        sow_on(garden, 0, crop_id, sow_day);
    }

    /// Ends days, nobody tending, up to the season's close
    fn next_season(garden: &mut Garden) -> SeasonBoundary {
        loop {
            match apply(garden, Verb::EndDay) {
                Outcome::Season(boundary) => return *boundary,
                Outcome::Day(_) => {}
                Outcome::Refused(reason) => panic!("{reason}"),
            }
        }
    }

    /// The outcomes of the bed's plantings that ended as this kind
    fn ended_as(garden: &Garden, bed: usize, kind: OutcomeKind) -> Vec<&PlantingOutcome> {
        garden.beds[bed]
            .plantings
            .iter()
            .filter_map(|planting| planting.outcome.as_ref())
            .filter(|outcome| outcome.kind == kind)
            .collect()
    }

    /// The garden's save restores to the same garden
    fn restores(garden: &Garden) {
        let restored =
            Garden::restore(&garden.save(), garden.place.clone(), garden.library.clone())
                .expect("a garden's own save restores");
        assert!(
            restored == *garden,
            "day {}: the restored garden differs",
            garden.day
        );
    }

    #[test]
    fn a_perennial_set_out_inside_its_window_bears_from_the_next_season() {
        let mut garden = garden();
        garden.accepted = true;
        // where the strawberry's window opens in this bed, read off a spring sowing
        let mut probe = garden.clone();
        sow_on(&mut probe, 0, "strawberry", 100);
        let opens = probe.beds[0]
            .standing()
            .expect("sown")
            .planting
            .harvest_start_day as u32;
        // set out a week into the window, which the planner dates from the sowing itself
        sow_on(&mut garden, 0, "strawberry", opens + 7);
        let standing = garden.beds[0].standing().expect("sown");
        assert_eq!(standing.planting.harvest_start_day, f64::from(opens + 7));
        // nothing to pick this season
        loop {
            match apply(&mut garden, Verb::EndDay) {
                Outcome::Season(_) => break,
                Outcome::Day(_) => assert!(
                    !garden.beds[0]
                        .standing()
                        .is_some_and(|planting| planting.ready),
                    "ripe on day {}",
                    garden.day
                ),
                Outcome::Refused(reason) => panic!("{reason}"),
            }
        }
        assert_eq!(garden.season, 2);
        assert!(
            !garden
                .history
                .iter()
                .any(|record| record.crop_id == "strawberry" && record.harvested)
        );
        let standing = garden.beds[0].standing().expect("it stands on");
        assert_eq!(standing.seasons_stood, 1);
        // and ripe the morning season 2's window opens
        apply(&mut garden, Verb::AcceptPlan);
        while !garden.beds[0]
            .standing()
            .is_some_and(|planting| planting.ready)
        {
            assert_eq!(garden.season, 2, "season 2's window never opened");
            apply(&mut garden, Verb::EndDay);
        }
        let standing = garden.beds[0].standing().expect("it stands");
        assert_eq!(f64::from(garden.day), standing.planting.harvest_start_day);
    }

    #[test]
    fn a_perennial_planted_in_season_one_stands_in_season_two_and_is_picked_in_its_window() {
        let mut garden = garden();
        perennial_in_bed_one(&mut garden, "strawberry");
        let sown_day = garden.day;
        // nobody picks it in season 1, so its window's close does, its first harvest earns its
        // card, and it stands on
        next_season(&mut garden);
        assert_eq!(garden.season, 2);
        assert!(garden.unlocked_cards().contains(&"strawberry"));
        assert!(garden.history.contains(&SeasonRecord {
            season: 1,
            year: Some(2022),
            bed_id: "bed-1".to_owned(),
            crop_id: "strawberry".to_owned(),
            harvested: true,
        }));
        let standing = garden.beds[0]
            .standing()
            .expect("the strawberry stands on")
            .clone();
        assert_eq!(standing.seasons_stood, 1);
        assert_eq!(
            (standing.sown_day, standing.set_out_day),
            (sown_day, sown_day)
        );
        assert!(standing.in_ground(1));
        assert!(!standing.ready && standing.gdd == 0.0 && !standing.thirsty);
        // its window is this year's: the catalog's harvest calendar on the year's frost dates
        let crop = garden.library.crop("strawberry").expect("strawberry");
        let calendar = crop_calendar(
            crop,
            &garden.year.site,
            &garden.beds[0].light,
            DEFAULT_FROST_PERCENTILE,
        );
        let window = (calendar.harvest.start, calendar.harvest.end);
        assert_eq!(
            (
                standing.planting.harvest_start_day,
                standing.planting.harvest_end_day
            ),
            window
        );
        // the plan offers its bed nothing, even once the row moves, and says what stands
        assert!(garden.plan.beds[0].offers.is_empty());
        assert!(
            garden.plan.beds[1..]
                .iter()
                .all(|plan| !plan.offers.is_empty())
        );
        let (_, east) = garden.row_span();
        apply(&mut garden, Verb::MoveRow { x_m: east });
        assert!(garden.plan.beds[0].offers.is_empty());
        assert!(legal_verbs(&garden).iter().all(|verb| !matches!(
            verb,
            Verb::Plant { bed: 0, .. } | Verb::ChooseOffer { bed: 0, .. }
        )));
        assert_eq!(
            garden.standing_line(0).as_deref(),
            Some("Bed 1: strawberry stands, its second season")
        );
        assert_eq!(garden.standing_line(1), None);
        assert_eq!(garden.status_word(0), "standing");
        let mut anniversary = garden.clone();
        anniversary.day = sown_day;
        assert_eq!(
            anniversary.status_word(0),
            "standing",
            "the anniversary of its sowing isn't a sowing"
        );
        restores(&garden);

        // it's ripe the morning its window opens, when H picks it
        apply(&mut garden, Verb::AcceptPlan);
        while !garden.beds[0]
            .standing()
            .is_some_and(|planting| planting.ready)
        {
            assert_eq!(garden.season, 2, "season 2's window never opened");
            apply(&mut garden, Verb::EndDay);
        }
        assert_eq!(f64::from(garden.day), window.0);
        let Outcome::Day(picked) = apply(&mut garden, Verb::Harvest { bed: 0 }) else {
            panic!("picking is a daily verb");
        };
        assert!(matches!(picked.events.as_slice(),
            [Event::Ended { bed: 0, outcome, .. }] if outcome.kind == OutcomeKind::Harvested));
        // the plant stands on behind the season's record, not ripe again this season
        let standing = garden.beds[0].standing().expect("it stands on once picked");
        assert_eq!((standing.seasons_stood, standing.ready), (1, false));
        assert!(garden.beds[0].harvest_over());
        assert_eq!(ended_as(&garden, 0, OutcomeKind::Harvested).len(), 1);
        if garden.needs.contains(&Need::Water { bed: 0 }) {
            apply(&mut garden, Verb::Water { bed: 0 });
        }
        assert_eq!(garden.status_word(0), "standing");
        assert!(matches!(
            apply(&mut garden, Verb::Harvest { bed: 0 }),
            Outcome::Refused(ref why) if why == "strawberry bears nothing more this season"
        ));
        restores(&garden);

        // its third season: one harvest a season remembered, and no second card
        let boundary = next_season(&mut garden);
        let season_two: Vec<_> = boundary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.bed_id == "bed-1")
            .map(|outcome| outcome.kind)
            .collect();
        assert_eq!(season_two, [OutcomeKind::Harvested]);
        assert!(
            !boundary
                .events
                .iter()
                .any(|event| matches!(event, Event::CardEarned { .. }))
        );
        let remembered = |season: u32| {
            garden
                .history
                .iter()
                .filter(|record| record.season == season && record.bed_id == "bed-1")
                .count()
        };
        assert_eq!((remembered(1), remembered(2)), (1, 1));
        assert_eq!(
            garden.standing_line(0).as_deref(),
            Some("Bed 1: strawberry stands, its third season")
        );
    }

    #[test]
    fn a_seasons_close_says_what_the_pests_took_and_a_season_of_no_harvest_says_nothing() {
        let mut garden = garden();
        sow_on(&mut garden, 0, "arugula", 99);
        sow_on(&mut garden, 2, "basil", 130);
        // nobody tends them, so each is picked when its window closes or lost to frost
        let boundary = next_season(&mut garden);
        let harvested: Vec<&PlantingOutcome> = boundary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
            .collect();
        assert!(!harvested.is_empty());
        assert_eq!(boundary.pests.len(), harvested.len());
        for (loss, outcome) in boundary.pests.iter().zip(&harvested) {
            assert_eq!(
                (garden.beds[loss.bed].id.as_str(), loss.crop_id.as_str()),
                (outcome.bed_id.as_str(), outcome.crop_id.as_str())
            );
            assert_eq!(loss.share, pest_yield_loss(outcome.pest_pressure));
            let said = format!("Pests took {}", percent(loss.share));
            assert!(
                outcome.explanation.contains(&said),
                "{}",
                outcome.explanation
            );
            assert_eq!(loss.line(), format!("{said} of the {}", loss.label));
        }
        // arugula was picked beside basil: half the garden's green area its family's, in 2022's
        // 1.04 times the typical year's degree-days
        assert_eq!(boundary.pests[0].line(), "Pests took 21% of the arugula");
        // the save holds each outcome's pressure to the bit
        restores(&garden);
        // a season nothing was sown in says nothing of pests
        let boundary = next_season(&mut garden);
        assert!(boundary.report.outcomes.is_empty());
        assert!(boundary.pests.is_empty());
    }

    #[test]
    fn a_winter_past_a_perennials_cold_limit_ends_it_in_the_gates_words() {
        let mut garden = garden();
        perennial_in_bed_one(&mut garden, "strawberry");
        // the next winter falls to -30 C, past strawberry's limit of -25 C
        for rating in &mut garden.place.site.hardiness {
            if let HardinessRating::Usda2023 {
                extreme_min_temp_c, ..
            } = rating
            {
                *extreme_min_temp_c = -30.0;
            }
        }
        let boundary = next_season(&mut garden);
        let crop = garden.library.crop("strawberry").expect("strawberry");
        let sentence = hardiness_gate(crop, &garden.year.site)
            .limiting
            .expect("the cold refuses strawberry")
            .explanation;
        assert_eq!(
            sentence,
            "The year's lowest temperature here averages -30.0 C, below this crop's -25.0 C cold limit"
        );
        assert!(matches!(boundary.events.last(),
            Some(Event::Ended { bed: 0, outcome, kg: None })
                if outcome.kind == OutcomeKind::Climate && outcome.explanation == sentence));
        // the bed is free on the first morning, and the plan offers it crops
        assert!(garden.beds[0].is_empty());
        assert_eq!(garden.beds[0].free_since, 1);
        assert_eq!(garden.status_word(0), "empty");
        assert_eq!(garden.standing_line(0), None);
        assert!(!garden.plan.beds[0].offers.is_empty());
    }

    #[test]
    fn a_winter_short_of_chill_leaves_a_perennial_standing_with_nothing_to_bear() {
        let mut garden = garden();
        // gooseberry needs 800 chilling hours, and season 2's year has none: no hour of it falls
        // between 0 and 7.2 C
        perennial_in_bed_one(&mut garden, "gooseberry");
        let mild = crate::garden::season_year(&garden.place, garden.seed, 2)
            .summary
            .year;
        let (_, weather) = garden
            .place
            .years
            .iter_mut()
            .find(|(year, _)| Some(*year) == mild)
            .expect("season 2's year is a measured one");
        for hour in &mut weather.dry_bulb_c {
            if (0.0..=7.2).contains(hour) {
                *hour = 10.0;
            }
        }
        let boundary = next_season(&mut garden);
        let crop = garden.library.crop("gooseberry").expect("gooseberry");
        let sentence = chill_gate(crop, &garden.year.site)
            .limiting
            .expect("the mild year refuses gooseberry its chill")
            .explanation;
        assert_eq!(
            sentence,
            "This site accumulates about 0 chilling hours, fewer than the 800 this crop needs to break dormancy cleanly"
        );
        let said = |events: &[Event]| {
            let chill = |event: &&Event| match event {
                Event::Ended { outcome, .. } => outcome.explanation == sentence,
                _ => false,
            };
            events.iter().filter(chill).count()
        };
        assert_eq!(said(&boundary.events), 1);
        // it stands, and its season is over before it began: never ripe, unpicked
        assert_eq!(
            garden.beds[0]
                .standing()
                .map(|planting| planting.seasons_stood),
            Some(1)
        );
        assert!(garden.beds[0].harvest_over());
        assert_eq!(garden.status_word(0), "standing");
        apply(&mut garden, Verb::AcceptPlan);
        let boundary = loop {
            match apply(&mut garden, Verb::EndDay) {
                Outcome::Day(report) => {
                    assert_eq!(said(&report.events), 0, "the sentence is shown once");
                    assert!(
                        garden.beds[0]
                            .standing()
                            .is_some_and(|planting| !planting.ready)
                    );
                }
                Outcome::Season(boundary) => break boundary,
                Outcome::Refused(reason) => panic!("{reason}"),
            }
        };
        // the season's report counts its bed as nothing picked, the ground remembers it, and in
        // season 3, a year with its chill, it stands on to bear again
        let gooseberry: Vec<_> = boundary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.bed_id == "bed-1")
            .map(|outcome| (outcome.kind, outcome.realized))
            .collect();
        assert_eq!(gooseberry, [(OutcomeKind::Climate, 0.0)]);
        assert!(garden.history.contains(&SeasonRecord {
            season: 2,
            year: mild,
            bed_id: "bed-1".to_owned(),
            crop_id: "gooseberry".to_owned(),
            harvested: false,
        }));
        assert_eq!(said(&boundary.events), 0);
        assert_eq!(
            garden.beds[0]
                .standing()
                .map(|planting| planting.seasons_stood),
            Some(2)
        );
        assert!(!garden.beds[0].harvest_over());
    }

    #[test]
    fn b_names_the_bed_it_built_and_the_arrows_the_rows_new_length() {
        use crate::screen::{Key, Screen, press};
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        let events = |outcome: Option<Outcome>| match outcome {
            Some(Outcome::Day(report)) => report.events,
            other => panic!("{other:?}"),
        };
        // each arrow's morning names the row's new count of module columns
        assert_eq!(
            events(press(Key::Up, &mut garden, &mut screen)),
            [Event::RowResized { columns: 7 }]
        );
        assert_eq!(
            events(press(Key::Down, &mut garden, &mut screen)),
            [Event::RowResized { columns: 6 }]
        );
        // and B's names the new bed by its index, the seventh, east of the row's end
        assert_eq!(
            events(press(Key::B, &mut garden, &mut screen)),
            [Event::BedBuilt { bed: 6 }]
        );
        assert_eq!((garden.beds.len(), garden.row_columns()), (7, 6));
    }
}
