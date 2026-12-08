//! The season boundary: the year's report with the season's own builders (`standing_of`,
//! `season_line`, `advise`), the ground's memory grown by its records as `simulate_season` grows
//! it, and the next season opened (DESIGN.md 4.1 and 4.2, Decision Record 14).
//!
//! The report carries no economy block: money is decision 5's "none" through walk. The harvest
//! share averages over every planting the season recorded, a refused one counting zero, as the
//! season's does.
//!
//! A perennial isn't ended at the year's end: it stands on in its bed into the next season, and
//! the ground remembers it every season it stands, as the planner's history does.
//!
//! What the pests took of each harvest is read off the report's outcomes, where the harvest left
//! it, so a shell can say "Pests took 14% of the kale" without the season's figures. What the
//! harvest weighed, what it and the row's electricity were worth in days, and what an hour of the
//! season's labor brought in are the game's own, read once the season is closed (`worth`)

use agv_agro::energy::{chain_options_for, pv_energy_report};
use agv_agro::simulation::{
    REMEMBERED, Standing, advise, percent, pest_yield_loss, season_line, standing_of,
};
use agv_agro::stages::is_perennial;
use agv_agro::types::{
    Advice, Crop, GroundCover, OutcomeKind, PlantingOutcome, SeasonRecord, SeasonReport,
};

use crate::day::{Event, PESTS_SAID_ABOVE, Picked, end, pick, unripe};
use crate::garden::{DAYS_PER_SEASON, Garden};
use crate::plan::Plan;
use crate::weather::DayLine;
use crate::worth::Worth;

/// What a season left, and what the next one offers
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonBoundary {
    pub report: SeasonReport,
    /// Over every season so far
    pub standing: Standing,
    /// The season in one line, `season_line`
    pub line: String,
    /// The coach's advice on the season, the report's own
    pub advice: Advice,
    /// The next season's plan, which the row's move rebuilds
    pub plan: Plan,
    /// What happened between the last morning and the year's end, the plantings it ended included,
    /// then what the winter did on the next season's first morning to each perennial standing on
    pub events: Vec<Event>,
    /// The quiet days passed over to reach the year's end
    pub skipped: Vec<DayLine>,
    /// Each harvest whose explanation says what the pests took, in the report's order. Empty in a
    /// season they took nothing from, which says nothing of pests
    pub pests: Vec<PestLoss>,
    /// What the season's harvest weighed, what it and the row's electricity were worth in days,
    /// and what an hour of its labor brought in, `Worth::closed` as the season closed
    pub worth: Worth,
}

/// What the pests took of one planting's harvest, as its explanation says it
#[derive(Debug, Clone, PartialEq)]
pub struct PestLoss {
    /// The bed's index in `Garden::beds`
    pub bed: usize,
    pub crop_id: String,
    /// The crop's first common name
    pub label: String,
    /// The share of the harvest the pests took, `pest_yield_loss` of the outcome's pressure
    pub share: f64,
}

impl PestLoss {
    /// The planner's words beside a pest figure. The share of a harvest lost at full pressure is
    /// the season's one unsourced number (`pest_yield_loss_at_full_pressure`), and the planner's
    /// seasons panel says so after each harvest it explains. The game says it after each harvest
    /// the pests took from, in one note with the water-shortage figure where water shortage took
    /// a share too (`day::estimates_note`), on the plan page's pest line, and wherever a shell
    /// prints a `line`
    pub const NOTE: &'static str =
        "The pest figure is the planner's own estimate, since no published figure exists";

    /// "Pests took 14% of the kale", the season's sentence with the crop named
    pub fn line(&self) -> String {
        format!("Pests took {} of the {}", percent(self.share), self.label)
    }

    /// Each harvest of a season's report whose explanation says what the pests took, in the
    /// report's order
    pub fn of(garden: &Garden, report: &SeasonReport) -> Vec<PestLoss> {
        report
            .outcomes
            .iter()
            .filter(|outcome| {
                outcome.kind == OutcomeKind::Harvested && outcome.pest_pressure > PESTS_SAID_ABOVE
            })
            .filter_map(|outcome| {
                let bed = garden
                    .beds
                    .iter()
                    .position(|bed| bed.id == outcome.bed_id)?;
                let id = outcome.crop_id.as_str();
                Some(PestLoss {
                    bed,
                    crop_id: outcome.crop_id.clone(),
                    label: garden.library.crop(id).map_or(id, Crop::label).to_owned(),
                    share: pest_yield_loss(outcome.pest_pressure),
                })
            })
            .collect()
    }
}

/// The year ends: a ripe planting nobody picked is picked, an annual still standing is unripe and
/// a perennial stands on, the report is written and the next season opens
pub(crate) fn close_season(
    garden: &mut Garden,
    mut events: Vec<Event>,
    skipped: Vec<DayLine>,
) -> SeasonBoundary {
    for index in 0..garden.beds.len() {
        let Some(planting) = garden.beds[index].standing() else {
            continue;
        };
        let perennial = garden
            .library
            .crop(&planting.planting.crop_id)
            .is_some_and(is_perennial);
        if planting.ready && planting.in_ground(DAYS_PER_SEASON) {
            pick(
                garden,
                index,
                Picked::YearEnded,
                DAYS_PER_SEASON,
                &mut events,
            );
        } else if !perennial {
            let outcome = unripe(garden, index);
            end(garden, index, outcome, DAYS_PER_SEASON, &mut events);
        }
    }
    // the next morning is the next season's first, so the year's last first harvests, picked by
    // hand on its last morning or at its end, earn their cards here
    for crop_id in garden.first_harvested_on(DAYS_PER_SEASON) {
        events.push(Event::CardEarned { crop_id });
    }

    let outcomes: Vec<PlantingOutcome> = garden
        .beds
        .iter()
        .flat_map(|bed| {
            bed.plantings
                .iter()
                .filter_map(|planting| planting.outcome.clone())
        })
        .collect();
    let harvest_index = (!outcomes.is_empty()).then(|| {
        outcomes
            .iter()
            .fold(0.0, |total, outcome| total + outcome.realized)
            / outcomes.len() as f64
    });
    let year = &garden.year;
    let energy = pv_energy_report(
        &year.site,
        std::slice::from_ref(&garden.row.array),
        &year.weather,
        &chain_options_for(&year.site, &year.weather, GroundCover::DEFAULT),
    );
    let energy_kwh = Some(energy.annual_ac_kwh);
    let energy_share = (energy.reference.annual_ac_kwh_per_m2_land > 0.0)
        .then(|| energy.annual_ac_kwh_per_m2_land / energy.reference.annual_ac_kwh_per_m2_land);
    let advice = advise(
        &outcomes,
        &year.summary,
        &garden.planner_plot(),
        harvest_index,
        energy_kwh,
    );
    // the ground's memory in the order the plantings ended, a day's in bed order, which is the
    // order the field guide's cards were earned in. A bed's own records keep their order, which is
    // all the rotation rule reads
    let mut ended: Vec<(u32, usize, &PlantingOutcome)> = garden
        .beds
        .iter()
        .enumerate()
        .flat_map(|(index, bed)| {
            bed.plantings.iter().filter_map(move |planting| {
                let day = planting.ended_on.unwrap_or(DAYS_PER_SEASON);
                planting
                    .outcome
                    .as_ref()
                    .map(|outcome| (day, index, outcome))
            })
        })
        .collect();
    ended.sort_by_key(|&(day, index, _)| (day, index));
    let mut records: Vec<SeasonRecord> = ended
        .into_iter()
        .map(|(_, _, outcome)| outcome)
        .filter(|outcome| REMEMBERED.contains(&outcome.kind))
        .map(|outcome| SeasonRecord {
            season: garden.season,
            year: year.summary.year,
            bed_id: outcome.bed_id.clone(),
            crop_id: outcome.crop_id.clone(),
            harvested: outcome.kind == OutcomeKind::Harvested,
        })
        .collect();
    // the ground remembers a perennial every season it stands: where none of this season's records
    // names one standing on, a record with nothing picked does
    for bed in &garden.beds {
        let Some(planting) = bed.standing() else {
            continue;
        };
        let crop_id = &planting.planting.crop_id;
        let remembered = records
            .iter()
            .any(|record| record.bed_id == bed.id && record.crop_id == *crop_id);
        if !remembered {
            records.push(SeasonRecord {
                season: garden.season,
                year: year.summary.year,
                bed_id: bed.id.clone(),
                crop_id: crop_id.clone(),
                harvested: false,
            });
        }
    }
    let report = SeasonReport {
        season: garden.season,
        year: year.summary.clone(),
        outcomes,
        harvest_index,
        energy_kwh,
        energy_share,
        advice: advice.clone(),
        economy: None,
    };
    garden.history.extend(records);
    garden.reports.push(report.clone());
    let standing = standing_of(&garden.reports);
    let line = season_line(&report);
    let pests = PestLoss::of(garden, &report);
    garden.open_season(garden.season + 1, &mut events);
    // once the next season has opened, which keeps the closed season's kilograms and minutes
    let worth = Worth::closed(garden, &report);
    SeasonBoundary {
        report,
        standing,
        line,
        advice,
        plan: garden.plan.clone(),
        events,
        skipped,
        pests,
        worth,
    }
}
