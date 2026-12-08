//! The season boundary: the year's report with the season's own builders (`standing_of`,
//! `season_line`, `advise`), the ground's memory grown by its records as `simulate_season` grows
//! it, and the next season opened (DESIGN.md 4.1 and 4.2, Decision Record 14).
//!
//! The report carries no economy block: money is decision 5's "none" through walk. The harvest
//! share averages over every planting the season recorded, a refused one counting zero, as the
//! season's does

use agv_agro::energy::{chain_options_for, pv_energy_report};
use agv_agro::simulation::{REMEMBERED, Standing, advise, season_line, standing_of};
use agv_agro::types::{
    Advice, GroundCover, OutcomeKind, PlantingOutcome, SeasonRecord, SeasonReport,
};

use crate::day::{Event, Picked, end, harvest, unripe};
use crate::garden::{DAYS_PER_SEASON, Garden};
use crate::plan::Plan;
use crate::weather::DayLine;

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
    /// What happened between the last morning and the year's end, the plantings it ended included
    pub events: Vec<Event>,
    /// The quiet days passed over to reach the year's end
    pub skipped: Vec<DayLine>,
}

/// The year ends: a ripe planting nobody picked is picked, anything else still standing is unripe,
/// the report is written and the next season opens
pub(crate) fn close_season(
    garden: &mut Garden,
    mut events: Vec<Event>,
    skipped: Vec<DayLine>,
) -> SeasonBoundary {
    for index in 0..garden.beds.len() {
        let Some(planting) = garden.beds[index].standing() else {
            continue;
        };
        let outcome = if planting.ready && planting.in_ground(DAYS_PER_SEASON) {
            harvest(garden, index, Picked::YearEnded)
        } else {
            unripe(garden, index)
        };
        end(garden, index, outcome, DAYS_PER_SEASON, &mut events);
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
    let records: Vec<SeasonRecord> = ended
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
    garden.open_season(garden.season + 1);
    SeasonBoundary {
        report,
        standing,
        line,
        advice,
        plan: garden.plan.clone(),
        events,
        skipped,
    }
}
