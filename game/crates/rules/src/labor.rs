//! The labor tally, Decision Record 7's "labor cost beside it": the minutes each verb takes in a
//! bed, and the garden's own sowings and picks at the same figures, summed over the season and said
//! at its close. A tally with no budget, so no verb is ever refused for want of time.
//!
//! The minutes are design figures for one bed of 3.0 by 1.2 m, with no source. Cryan et al. 2024
//! (`cryan2024-three-sisters-labor` in the ledger) measured task labor for three crops, maize,
//! beans and squash, and may replace them

use agv_agro::types::SeasonReport;

use crate::day::Event;
use crate::garden::Garden;
use crate::verbs::Verb;

/// Planting a bed of 3.0 by 1.2 m, a design figure with no source
pub const PLANT_MINUTES: f64 = 20.0;

/// Watering a bed of 3.0 by 1.2 m by hand, a design figure with no source
pub const WATER_MINUTES: f64 = 6.0;

/// Harvesting a bed of 3.0 by 1.2 m, a design figure with no source
pub const HARVEST_MINUTES: f64 = 15.0;

/// Digging up the plant standing in a bed of 3.0 by 1.2 m, a design figure with no source
pub const DIG_UP_MINUTES: f64 = 15.0;

/// Building a bed of 3.0 by 1.2 m on the plot's grass between seasons, a design figure with no
/// source: two hours to cut the turf, loosen the ground and edge the bed
pub const BUILD_BED_MINUTES: f64 = 120.0;

/// The minutes a verb takes once it does its work. Building a bed goes on the tally of the season
/// it's built before, as every verb between seasons does. The verbs that work no bed by hand take
/// none: ending the day, moving the row or changing its length, choosing a bed's first crop and
/// accepting the plan. Laying drip or taking it off takes none too, a design choice, and so does
/// drip's watering. The work the garden does on its own costs the figure of the verb that does it
/// by hand: a sowing the accepted plan makes on its day costs a planting (`day::sow_the_plan`), and
/// a ripe planting nobody picked costs a harvest when it's picked at its window's close or the
/// year's end (`day::pick`)
pub fn minutes(verb: &Verb) -> f64 {
    match verb {
        Verb::Plant { .. } => PLANT_MINUTES,
        Verb::Water { .. } => WATER_MINUTES,
        Verb::Harvest { .. } => HARVEST_MINUTES,
        Verb::DigUp { .. } => DIG_UP_MINUTES,
        Verb::BuildBed => BUILD_BED_MINUTES,
        Verb::EndDay
        | Verb::MoveRow { .. }
        | Verb::ResizeRow { .. }
        | Verb::ChooseOffer { .. }
        | Verb::Drip { .. }
        | Verb::AcceptPlan => 0.0,
    }
}

/// Whether a verb's events show it did its work in a bed: a watering, a planting's end, a sowing,
/// a dig-up or a bed built. `apply` adds the verb's minutes only then, so a refusal costs nothing
pub(crate) fn worked(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::Watered { .. }
                | Event::Ended { .. }
                | Event::Sown { .. }
                | Event::DugUp { .. }
                | Event::BedBuilt { .. }
        )
    })
}

/// The minutes of the season this report closed, as its close says them: the garden's last
/// closed season's, for that season's report. `None` for an earlier season's report, and for a
/// season that closed before the garden kept the tally
pub fn closed_minutes(garden: &Garden, report: &SeasonReport) -> Option<f64> {
    let last = garden.reports.last()?;
    garden
        .closed_labor_minutes
        .filter(|_| last.season == report.season)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::Need;
    use crate::verbs::{Outcome, apply};
    use agv_agro::types::OutcomeKind;

    #[test]
    fn a_watered_bed_adds_six_minutes_and_a_refused_watering_adds_none() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        assert_eq!(garden.labor_minutes, 0.0);
        // a refusal: nothing grows in bed 1 yet
        assert!(matches!(
            apply(&mut garden, Verb::Water { bed: 0 }),
            Outcome::Refused(_)
        ));
        assert_eq!(garden.labor_minutes, 0.0);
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
        // the plan's own sowings so far
        let before = garden.labor_minutes;
        assert!(matches!(
            apply(&mut garden, Verb::Water { bed }),
            Outcome::Day(_)
        ));
        assert_eq!(garden.labor_minutes, before + WATER_MINUTES);
        assert_eq!(WATER_MINUTES, 6.0);
        // a second watering the same morning is refused and costs nothing
        assert!(matches!(
            apply(&mut garden, Verb::Water { bed }),
            Outcome::Refused(_)
        ));
        assert_eq!(garden.labor_minutes, before + WATER_MINUTES);
    }

    #[test]
    fn a_season_on_space_alone_counts_the_plans_sowings_and_the_gardens_own_picks() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // accepting the plan works no bed by hand, and its first morning's sowings cost a planting
        // each, as each morning's do after it
        let mut sowings = 0;
        let mut picks = 0;
        let mut count = |events: &[Event]| {
            for event in events {
                match event {
                    Event::Sown { .. } => sowings += 1,
                    // a pick ends a planting harvested or too dark, which nothing else does
                    Event::Ended { outcome, .. }
                        if matches!(
                            outcome.kind,
                            OutcomeKind::Harvested | OutcomeKind::TooDark
                        ) =>
                    {
                        picks += 1;
                    }
                    _ => {}
                }
            }
        };
        let Outcome::Day(accepted) = apply(&mut garden, Verb::AcceptPlan) else {
            panic!("the plan is accepted between seasons");
        };
        count(&accepted.events);
        let boundary = loop {
            match apply(&mut garden, Verb::EndDay) {
                Outcome::Day(report) => count(&report.events),
                Outcome::Season(boundary) => break boundary,
                Outcome::Refused(reason) => panic!("{reason}"),
            }
        };
        count(&boundary.events);
        assert!(sowings > 0 && picks > 0, "{sowings} sowings, {picks} picks");
        let minutes = f64::from(sowings) * PLANT_MINUTES + f64::from(picks) * HARVEST_MINUTES;
        assert_eq!(closed_minutes(&garden, &boundary.report), Some(minutes));
        assert_eq!(boundary.worth.labor_minutes, Some(minutes));
        // the season's only harvests were the garden's own picks
        let harvested = boundary
            .report
            .outcomes
            .iter()
            .filter(|outcome| matches!(outcome.kind, OutcomeKind::Harvested | OutcomeKind::TooDark))
            .count();
        assert_eq!(harvested, picks as usize);
    }

    #[test]
    fn each_verb_takes_its_figure_and_the_rest_take_none() {
        let bed = 0;
        let crop_id = "arugula".to_owned();
        assert_eq!(
            minutes(&Verb::Plant {
                bed,
                crop_id: crop_id.clone()
            }),
            20.0
        );
        assert_eq!(minutes(&Verb::Water { bed }), 6.0);
        assert_eq!(minutes(&Verb::Harvest { bed }), 15.0);
        assert_eq!(minutes(&Verb::DigUp { bed }), 15.0);
        for verb in [
            Verb::EndDay,
            Verb::MoveRow { x_m: 1.0 },
            Verb::ChooseOffer { bed, crop_id },
            Verb::Drip { bed },
            Verb::AcceptPlan,
        ] {
            assert_eq!(minutes(&verb), 0.0, "{verb:?}");
        }
    }

    #[test]
    fn the_season_closes_with_its_minutes_and_the_next_starts_from_zero() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        assert_eq!(garden.closed_labor_minutes, None);
        garden.labor_minutes = 42.0;
        garden.day = crate::DAYS_PER_SEASON;
        garden.between_seasons = false;
        let Outcome::Season(boundary) = apply(&mut garden, Verb::EndDay) else {
            panic!("the year's last day closes the season");
        };
        assert_eq!(garden.labor_minutes, 0.0);
        assert_eq!(garden.closed_labor_minutes, Some(42.0));
        assert_eq!(closed_minutes(&garden, &boundary.report), Some(42.0));
        // an earlier season's report isn't the one the garden kept the minutes of
        let mut earlier = boundary.report.clone();
        earlier.season = 0;
        assert_eq!(closed_minutes(&garden, &earlier), None);
    }
}
