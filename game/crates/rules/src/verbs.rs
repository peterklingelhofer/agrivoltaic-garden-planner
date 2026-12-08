//! The verbs (DESIGN.md decision 26): daily, plant, water, harvest and end day, and between
//! seasons, move the row, lengthen or shorten it, build a bed, choose a bed's first crop, dig up a
//! plant, lay drip on a bed or take it off, and accept the plan. `check` says why a verb won't do,
//! `apply` does it, and `legal_verbs` lists what would succeed this morning

use agv_agro::clock::day_label;
use agv_agro::types::IrrigationMethod;

use crate::boundary::SeasonBoundary;
use crate::day::{
    DayReport, Event, Picked, Sowing, end_day, needs_of, pick, record_sowing, report, sow,
    sow_the_plan,
};
use crate::garden::{Garden, MAX_BEDS, ROW_COLUMNS_MAX, ROW_COLUMNS_MIN, irrigation_of};
use crate::labor;
use crate::text::liters_words;

/// What the player can do. A bed is its index in `Garden::beds`
#[derive(Debug, Clone, PartialEq)]
pub enum Verb {
    /// Sow a crop the plan offers for the bed, today, indoors where the calendar starts it
    /// indoors
    Plant { bed: usize, crop_id: String },
    /// Give the bed its readily available water from the barrel, which lands in today's balance
    Water { bed: usize },
    /// Pick the planting standing in the bed, once it's ripe
    Harvest { bed: usize },
    /// Close the day, and every quiet day after it
    EndDay,
    /// Between seasons: the row's west edge to `x_m` east of the plot's corner
    MoveRow { x_m: f64 },
    /// Between seasons: the row as `columns` module columns, its west edge where it stands, and
    /// every bed's light and the plan rebuilt as after a move
    ResizeRow { columns: u32 },
    /// Between seasons, before the plan is accepted: the bed's offer of this crop moves to the
    /// front of its offers, so it sows first, and the others follow it in their order
    ChooseOffer { bed: usize, crop_id: String },
    /// Between seasons, before the plan is accepted: the plant standing in the bed comes out, so
    /// the bed is free from the season's first day and the plan offers it crops. The ground keeps
    /// its memory of the seasons the plant stood
    DigUp { bed: usize },
    /// Between seasons: drip goes on the bed, so the barrel waters it each morning it wants water,
    /// or comes off it where it's on, and the bed is watered by hand again
    Drip { bed: usize },
    /// Between seasons: a new bed on the middle band, `Garden::next_bed`, with the place's soil,
    /// watered by hand, and the plan rebuilt to offer it crops. The rebuilt plan waits to be
    /// accepted
    BuildBed,
    /// Between seasons: the plan's crops go in on their sowing days as the season runs
    AcceptPlan,
}

/// What a verb did
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The morning the verb leaves: after a daily or seasonal verb the same morning, and after
    /// `EndDay` the first morning that needs the player
    Day(DayReport),
    /// The season closed, and the next one is on its first morning
    Season(Box<SeasonBoundary>),
    /// The verb can't be done, and why. Nothing changed
    Refused(String),
}

/// Why a verb can't be done this morning, `Ok` where it can
pub fn check(garden: &Garden, verb: &Verb) -> Result<(), String> {
    let bed_of = |index: usize| {
        garden
            .beds
            .get(index)
            .ok_or_else(|| format!("There's no bed {}", index + 1))
    };
    let crop_label = |id: &str| {
        garden
            .library
            .crop(id)
            .map_or(id, |crop| crop.label())
            .to_owned()
    };
    match verb {
        Verb::EndDay => Ok(()),
        Verb::Plant { bed, crop_id } => {
            let bed_index = *bed;
            let bed = bed_of(bed_index)?;
            if let Some(standing) = bed.standing() {
                return Err(format!(
                    "{} already has {} in it",
                    bed.label,
                    crop_label(&standing.planting.crop_id)
                ));
            }
            let offer = garden
                .plan
                .beds
                .get(bed_index)
                .and_then(|plan| plan.offers.iter().find(|offer| offer.crop_id == *crop_id))
                .ok_or_else(|| {
                    format!(
                        "{} isn't on this season's plan for {}",
                        crop_label(crop_id),
                        bed.label
                    )
                })?;
            match sow(garden, bed_index, offer, garden.day)? {
                Sowing::Sown(_) => Ok(()),
                Sowing::Refused(_, outcome) => Err(outcome.explanation),
            }
        }
        Verb::Water { bed } => {
            let index = *bed;
            let bed = bed_of(index)?;
            if !bed
                .standing()
                .is_some_and(|planting| planting.in_ground(garden.day))
            {
                return Err(format!("{} has nothing growing in it", bed.label));
            }
            if !bed.irrigated() {
                return Err(format!("{} has no irrigation", bed.label));
            }
            if bed.watered_mm > 0.0 {
                return Err(format!("{} was watered this morning", bed.label));
            }
            // the barrel's level to the liter below, and the bed's need to the liter above, so the
            // two never read alike
            let (_, liters) = garden.watering(index);
            if garden.barrel.liters < liters {
                return Err(format!(
                    "The barrel has {} and this bed needs {}. Rain fills it",
                    liters_words(garden.barrel.liters.floor()),
                    liters_words(liters.ceil()),
                ));
            }
            Ok(())
        }
        Verb::Harvest { bed } => {
            let bed = bed_of(*bed)?;
            let standing = bed
                .standing()
                .ok_or_else(|| format!("{} has nothing growing in it", bed.label))?;
            if standing.ready {
                return Ok(());
            }
            let label = crop_label(&standing.planting.crop_id);
            if bed.harvest_over() {
                return Err(format!("{label} bears nothing more this season"));
            }
            let thermal = garden
                .library
                .crop(&standing.planting.crop_id)
                .and_then(|crop| crop.thermal);
            Err(match thermal {
                Some(thermal) if standing.gdd < thermal.gdd_to_maturity => format!(
                    "{label} isn't ripe: it has {:.0} of the {:.0} degree-days it needs",
                    standing.gdd, thermal.gdd_to_maturity,
                ),
                _ => format!(
                    "{label} isn't ripe: its harvest opens on {}",
                    day_label(standing.planting.harvest_start_day),
                ),
            })
        }
        Verb::MoveRow { x_m } => {
            if !garden.between_seasons {
                return Err("The row moves between seasons".to_owned());
            }
            let (west, east) = garden.row_span();
            if !x_m.is_finite() || *x_m < west || *x_m > east {
                return Err(format!(
                    "The row's west edge stays on the plot, between {west:.1} and {east:.1} m"
                ));
            }
            let moved = garden.row.moved_to(*x_m).footprint;
            if let Some(bed) = garden
                .beds
                .iter()
                .find(|bed| bed.footprint.overlaps(&moved))
            {
                return Err(format!("The row would stand over {}", bed.label));
            }
            Ok(())
        }
        Verb::ResizeRow { columns } => {
            if !garden.between_seasons {
                return Err("The row changes length between seasons".to_owned());
            }
            if *columns < ROW_COLUMNS_MIN {
                return Err(format!(
                    "The row is {ROW_COLUMNS_MIN} module columns at its shortest"
                ));
            }
            if *columns > ROW_COLUMNS_MAX {
                return Err(format!(
                    "The row is {ROW_COLUMNS_MAX} module columns at its longest"
                ));
            }
            let resized = garden
                .resized_row(*columns)
                .map_err(|error| error.to_string())?
                .footprint;
            if !garden.plot.contains(&resized) {
                return Err(
                    "The row would run off the plot's east edge. Move it west first".to_owned(),
                );
            }
            if let Some(bed) = garden
                .beds
                .iter()
                .find(|bed| bed.footprint.overlaps(&resized))
            {
                return Err(format!("The row would stand over {}", bed.label));
            }
            Ok(())
        }
        Verb::ChooseOffer { bed, crop_id } => {
            let bed_index = *bed;
            let bed = bed_of(bed_index)?;
            if !garden.between_seasons {
                return Err("A bed's first crop is chosen between seasons".to_owned());
            }
            if garden.accepted {
                return Err("An accepted plan keeps its crops".to_owned());
            }
            let offered = garden
                .plan
                .beds
                .get(bed_index)
                .is_some_and(|plan| plan.offers.iter().any(|offer| offer.crop_id == *crop_id));
            if !offered {
                return Err(format!(
                    "{} isn't on offer for {}",
                    crop_label(crop_id),
                    bed.label
                ));
            }
            Ok(())
        }
        Verb::Drip { bed } => {
            bed_of(*bed)?;
            if !garden.between_seasons {
                return Err("Drip goes on or comes off a bed between seasons".to_owned());
            }
            Ok(())
        }
        Verb::BuildBed => {
            if !garden.between_seasons {
                return Err("A bed is built between seasons".to_owned());
            }
            if garden.beds.len() >= MAX_BEDS {
                return Err(format!(
                    "The plot holds {MAX_BEDS} beds, and all {MAX_BEDS} are built"
                ));
            }
            if garden.next_bed().is_none() {
                if garden.full_beside_the_row() {
                    let built = garden.beds.len();
                    return Err(format!(
                        "The plot holds {built} beds beside the row, and all {built} are built"
                    ));
                }
                return Err(
                    "The row stands over the ground left for a bed. Move it or shorten it first"
                        .to_owned(),
                );
            }
            Ok(())
        }
        Verb::DigUp { bed } => {
            let bed = bed_of(*bed)?;
            if !garden.between_seasons {
                return Err("A plant is dug up between seasons".to_owned());
            }
            if garden.accepted {
                return Err("A plant is dug up before the plan is accepted".to_owned());
            }
            if bed.is_empty() {
                return Err(format!("{} has nothing to dig up", bed.label));
            }
            Ok(())
        }
        Verb::AcceptPlan => {
            if !garden.between_seasons {
                return Err("The plan is accepted between seasons".to_owned());
            }
            if garden.accepted {
                return Err("This season's plan is already accepted".to_owned());
            }
            Ok(())
        }
    }
}

/// Applies one verb to the garden, and adds its minutes to the season's labor tally where it did
/// its work in a bed. A verb `check` refuses changes nothing, the tally included
pub fn apply(garden: &mut Garden, verb: Verb) -> Outcome {
    if let Err(reason) = check(garden, &verb) {
        return Outcome::Refused(reason);
    }
    let mut events = Vec::new();
    let day = garden.day;
    let minutes = labor::minutes(&verb);
    match verb {
        Verb::EndDay => return end_day(garden),
        Verb::Plant { bed, crop_id } => {
            let offer = garden.plan.beds[bed]
                .offers
                .iter()
                .find(|offer| offer.crop_id == crop_id)
                .cloned();
            if let Some(Ok(Sowing::Sown(planting))) =
                offer.map(|offer| sow(garden, bed, &offer, day))
            {
                garden.beds[bed].tried.push(crop_id);
                record_sowing(garden, bed, planting, &mut events);
            }
        }
        Verb::Water { bed } => {
            let (mm, liters) = garden.watering(bed);
            if garden.barrel.draw(liters) {
                garden.beds[bed].watered_mm = mm;
                events.push(Event::Watered { bed, mm });
            }
        }
        Verb::Harvest { bed } => pick(garden, bed, Picked::ByHand, day, &mut events),
        Verb::MoveRow { x_m } => {
            garden.row = garden.row.moved_to(x_m);
            garden.relight();
            garden.accepted = false;
            events.push(Event::RowMoved { x_m });
        }
        Verb::ResizeRow { columns } => {
            if let Ok(row) = garden.resized_row(columns) {
                garden.row = row;
                garden.relight();
                garden.accepted = false;
                events.push(Event::RowResized { columns });
            }
        }
        Verb::ChooseOffer { bed, crop_id } => {
            let plan = &mut garden.plan.beds[bed];
            plan.choose(&crop_id);
            events.push(Event::OfferChosen {
                bed_id: plan.bed_id.clone(),
                crop_id,
            });
        }
        Verb::DigUp { bed } => {
            // the plant goes, and so does the record of this season that a winter short of chill
            // ended this morning, since the plant won't stand this season
            let this = &mut garden.beds[bed];
            if let Some(standing) = this.standing().map(|planting| planting.planting.clone()) {
                this.plantings
                    .retain(|planting| planting.planting.id != standing.id);
                this.free_since = day;
                events.push(Event::DugUp {
                    bed_id: this.id.clone(),
                    crop_id: standing.crop_id,
                });
            }
            garden.replan();
        }
        Verb::Drip { bed } => {
            let on = !garden.beds[bed].drip();
            let method = if on {
                IrrigationMethod::Drip
            } else {
                IrrigationMethod::Hand
            };
            garden.beds[bed].irrigation = irrigation_of(method);
            events.push(Event::Drip { bed, on });
        }
        Verb::BuildBed => {
            if let Some(footprint) = garden.next_bed() {
                let bed = garden.build_bed(footprint);
                garden.accepted = false;
                events.push(Event::BedBuilt { bed });
            }
        }
        Verb::AcceptPlan => {
            garden.accepted = true;
            events.push(Event::PlanAccepted);
            sow_the_plan(garden, &mut events);
        }
    }
    if labor::worked(&events) {
        garden.labor_minutes += minutes;
    }
    garden.needs = needs_of(garden);
    Outcome::Day(report(garden, events, Vec::new()))
}

/// This morning as a report with nothing new in it: the date, the weather and the needs. The
/// first morning of a garden, before any verb, reads this way
pub fn morning(garden: &Garden) -> DayReport {
    report(garden, Vec::new(), Vec::new())
}

/// Every verb that would succeed this morning. The row's stops are its two ends and its middle,
/// though `MoveRow` takes any `x_m` inside `Garden::row_span`
pub fn legal_verbs(garden: &Garden) -> Vec<Verb> {
    let mut candidates = vec![Verb::EndDay];
    if garden.between_seasons {
        candidates.push(Verb::AcceptPlan);
        candidates.push(Verb::BuildBed);
        let columns = garden.row_columns();
        candidates.push(Verb::ResizeRow {
            columns: columns + 1,
        });
        candidates.push(Verb::ResizeRow {
            columns: columns.saturating_sub(1),
        });
        let (west, east) = garden.row_span();
        for x_m in [west, (west + east) / 2.0, east] {
            if x_m != garden.row.footprint.x {
                candidates.push(Verb::MoveRow { x_m });
            }
        }
    }
    for index in 0..garden.beds.len() {
        candidates.push(Verb::Water { bed: index });
        candidates.push(Verb::Harvest { bed: index });
        if let Some(plan) = garden.plan.beds.get(index) {
            for offer in &plan.offers {
                candidates.push(Verb::Plant {
                    bed: index,
                    crop_id: offer.crop_id.clone(),
                });
                candidates.push(Verb::ChooseOffer {
                    bed: index,
                    crop_id: offer.crop_id.clone(),
                });
            }
        }
        candidates.push(Verb::DigUp { bed: index });
        candidates.push(Verb::Drip { bed: index });
    }
    candidates
        .into_iter()
        .filter(|verb| check(garden, verb).is_ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::Need;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    /// Ends days until a morning holds a need of this kind, inside the first season
    fn until(garden: &mut Garden, wanted: fn(&Need) -> bool) -> Need {
        loop {
            if let Some(need) = garden.needs.iter().find(|need| wanted(need)) {
                return need.clone();
            }
            assert_eq!(garden.season, 1, "the first season ran out first");
            for need in garden.needs.clone() {
                if let Need::Harvest { bed, .. } = need {
                    apply(garden, Verb::Harvest { bed });
                }
            }
            apply(garden, Verb::EndDay);
        }
    }

    #[test]
    fn a_refused_verb_says_why_and_changes_nothing() {
        let mut garden = garden();
        let before = garden.clone();
        let tomato = apply(
            &mut garden,
            Verb::Plant {
                bed: 0,
                crop_id: "tomato".to_owned(),
            },
        );
        assert!(
            matches!(tomato, Outcome::Refused(ref why) if why.contains("isn't on this season's plan"))
        );
        let first = garden.plan.beds[0].offers[0].crop_id.clone();
        let early = apply(
            &mut garden,
            Verb::Plant {
                bed: 0,
                crop_id: first,
            },
        );
        assert!(matches!(early, Outcome::Refused(ref why) if why.contains("is sown from")));
        let dry = apply(&mut garden, Verb::Water { bed: 0 });
        assert!(
            matches!(dry, Outcome::Refused(ref why) if why == "Bed 1 has nothing growing in it")
        );
        // H on an empty bed: the rules say why, in the words they use for watering one
        let bare = apply(&mut garden, Verb::Harvest { bed: 0 });
        assert!(
            matches!(bare, Outcome::Refused(ref why) if why == "Bed 1 has nothing growing in it")
        );
        assert!(matches!(
            apply(&mut garden, Verb::Water { bed: 9 }),
            Outcome::Refused(_)
        ));
        assert_eq!(garden, before);
    }

    #[test]
    fn the_row_moves_between_seasons_and_stays_on_the_plot() {
        let mut garden = garden();
        let (west, east) = garden.row_span();
        assert!(matches!(
            apply(&mut garden, Verb::MoveRow { x_m: east + 0.5 }),
            Outcome::Refused(_)
        ));
        assert!(matches!(
            apply(&mut garden, Verb::MoveRow { x_m: f64::NAN }),
            Outcome::Refused(_)
        ));
        apply(&mut garden, Verb::AcceptPlan);
        assert!(garden.accepted);
        // moved to the east end, the row leaves the west column of beds in open sky and covers
        // the east one, and the beds' light and the plan follow
        let moved = apply(&mut garden, Verb::MoveRow { x_m: east });
        assert!(
            matches!(moved, Outcome::Day(ref report) if report.events == [Event::RowMoved { x_m: east }])
        );
        assert!(
            !garden.accepted,
            "a moved row's plan waits to be accepted again"
        );
        assert_eq!(garden.row.shares(&garden.beds[0].footprint).open(), 1.0);
        assert_eq!(garden.row.shares(&garden.beds[2].footprint).front, 1.0);
        assert!(garden.beds[0].light.monthly_rsr[0] < garden.beds[2].light.monthly_rsr[0]);
        // once the season runs, the row stays put
        apply(&mut garden, Verb::EndDay);
        let late = apply(&mut garden, Verb::MoveRow { x_m: west });
        assert!(
            matches!(late, Outcome::Refused(ref why) if why == "The row moves between seasons")
        );
        assert!(matches!(
            apply(&mut garden, Verb::AcceptPlan),
            Outcome::Refused(_)
        ));
    }

    #[test]
    fn the_accepted_plan_sows_each_bed_on_its_first_offers_day() {
        let mut garden = garden();
        apply(&mut garden, Verb::AcceptPlan);
        let plan = &garden.plan.beds[0];
        let earliest = |offers: &mut dyn Iterator<Item = &crate::plan::Offer>| {
            offers
                .min_by(|a, b| a.sow_day.total_cmp(&b.sow_day))
                .cloned()
                .expect("bed 1 has offers")
        };
        // the earliest the plan sows: bed 1's perennial opens first, and nobody chose it
        let first = earliest(
            &mut plan
                .offers
                .iter()
                .filter(|offer| plan.sows(&garden.library, offer)),
        );
        let perennial = earliest(&mut plan.offers.iter());
        assert!(perennial.sow_day < first.sow_day && !plan.sows(&garden.library, &perennial));
        while garden.day <= first.sow_day as u32 {
            apply(&mut garden, Verb::EndDay);
        }
        let sown = &garden.beds[0].plantings[0];
        assert_eq!(sown.planting.crop_id, first.crop_id);
        assert_eq!(f64::from(sown.sown_day), first.sow_day);
        assert_eq!(sown.planting.harvest_start_day, first.harvest_start_day);
    }

    #[test]
    fn a_chosen_offer_sows_first_and_its_refusals_say_why() {
        let mut garden = garden();
        // the plan sows the earliest sowing day first, so choose the offer a bed would sow last,
        // in a bed whose offers don't all open on one day
        let latest = |offers: &[crate::plan::Offer]| {
            offers
                .iter()
                .max_by(|a, b| a.sow_day.total_cmp(&b.sow_day))
                .cloned()
                .expect("every bed has offers")
        };
        let bed = (0..garden.beds.len())
            .find(|&bed| {
                let offers = &garden.plan.beds[bed].offers;
                offers
                    .iter()
                    .any(|offer| offer.sow_day < latest(offers).sow_day)
            })
            .expect("a bed whose offers open on different days");
        let offers = garden.plan.beds[bed].offers.clone();
        let last = latest(&offers);
        let label = garden.beds[bed].label.clone();
        let choose = |crop_id: &str| Verb::ChooseOffer {
            bed,
            crop_id: crop_id.to_owned(),
        };
        let refused = |garden: &mut Garden, verb: Verb| match apply(garden, verb) {
            Outcome::Refused(why) => why,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            refused(&mut garden, choose("apple")),
            format!("apple isn't on offer for {label}")
        );
        let chosen = apply(&mut garden, choose(&last.crop_id));
        let event = Event::OfferChosen {
            bed_id: garden.beds[bed].id.clone(),
            crop_id: last.crop_id.clone(),
        };
        assert!(matches!(chosen, Outcome::Day(ref report) if report.events == [event]));
        // it leads, and the others keep their order behind it as successions
        let mut expected = vec![last.crop_id.clone()];
        expected.extend(
            offers
                .iter()
                .map(|offer| offer.crop_id.clone())
                .filter(|id| *id != last.crop_id),
        );
        let order: Vec<String> = garden.plan.beds[bed]
            .offers
            .iter()
            .map(|offer| offer.crop_id.clone())
            .collect();
        assert_eq!(order, expected);
        apply(&mut garden, Verb::AcceptPlan);
        assert_eq!(
            refused(&mut garden, choose(&last.crop_id)),
            "An accepted plan keeps its crops"
        );
        while garden.beds[bed].plantings.is_empty() {
            apply(&mut garden, Verb::EndDay);
        }
        let first = &garden.beds[bed].plantings[0];
        assert_eq!(first.planting.crop_id, last.crop_id);
        assert_eq!(f64::from(first.sown_day), last.sow_day);
        assert_eq!(
            refused(&mut garden, choose(&last.crop_id)),
            "A bed's first crop is chosen between seasons"
        );
    }

    #[test]
    fn a_chosen_first_crop_survives_a_row_move_where_the_new_plan_still_offers_it() {
        let mut garden = garden();
        for bed in 0..garden.beds.len() {
            let crop_id = garden.plan.beds[bed].offers[1].crop_id.clone();
            apply(&mut garden, Verb::ChooseOffer { bed, crop_id });
        }
        let chosen: Vec<String> = garden
            .plan
            .beds
            .iter()
            .map(|plan| plan.offers[0].crop_id.clone())
            .collect();
        // to the east end, which puts the back beds' strip over the east column
        let (_, east) = garden.row_span();
        apply(&mut garden, Verb::MoveRow { x_m: east });
        let kept: Vec<bool> = garden
            .plan
            .beds
            .iter()
            .zip(&chosen)
            .map(|(plan, crop_id)| {
                let offered = plan.offers.iter().any(|offer| offer.crop_id == *crop_id);
                assert_eq!(plan.chosen, offered, "{}", plan.bed_id);
                assert_eq!(
                    plan.offers[0].crop_id == *crop_id,
                    offered,
                    "{}",
                    plan.bed_id
                );
                offered
            })
            .collect();
        assert!(kept.contains(&true) && kept.contains(&false), "{kept:?}");
    }

    #[test]
    fn a_plant_dug_up_between_seasons_frees_its_bed_for_this_seasons_plan() {
        let mut garden = crate::plan::a_perennial_standing();
        let crop_id = garden.beds[0]
            .standing()
            .expect("a perennial stands in bed 1")
            .planting
            .crop_id
            .clone();
        assert!(garden.plan.beds[0].offers.is_empty());
        // bed 2's second crop chosen first, which the plan rebuilt for bed 1 keeps
        let second = garden.plan.beds[1].offers[1].crop_id.clone();
        apply(
            &mut garden,
            Verb::ChooseOffer {
                bed: 1,
                crop_id: second.clone(),
            },
        );
        let verbs = legal_verbs(&garden);
        assert!(verbs.contains(&Verb::DigUp { bed: 0 }));
        assert!(!verbs.contains(&Verb::DigUp { bed: 1 }));
        let before = garden.clone();
        let event = Event::DugUp {
            bed_id: "bed-1".to_owned(),
            crop_id,
        };
        let dug = apply(&mut garden, Verb::DigUp { bed: 0 });
        assert!(matches!(dug, Outcome::Day(ref report) if report.events == [event]));
        // its minutes count toward the season it opens, and the last close keeps its own, the
        // plan's sowings and the garden's own picks of a season nobody tended
        assert_eq!(
            garden.labor_minutes,
            before.labor_minutes + labor::DIG_UP_MINUTES
        );
        assert_eq!(garden.closed_labor_minutes, before.closed_labor_minutes);
        assert!(
            garden
                .closed_labor_minutes
                .is_some_and(|minutes| minutes > 0.0)
        );
        assert!(garden.beds[0].plantings.is_empty());
        assert_eq!(garden.beds[0].free_since, 1);
        assert_eq!(garden.status_word(0), "empty");
        assert_eq!(garden.standing_line(0), None);
        assert_eq!(garden.plan.beds[0].offers.len(), crate::OFFERS_PER_BED);
        assert_eq!(garden.plan.beds[1..], before.plan.beds[1..]);
        assert_eq!(garden.plan.beds[1].offers[0].crop_id, second);
        // the ground remembers the season it stood, and the save holds the dug-up bed
        assert_eq!(garden.history, before.history);
        let restored =
            Garden::restore(&garden.save(), garden.place.clone(), garden.library.clone())
                .expect("a garden's own save restores");
        assert!(restored == garden);
        // and the plan sows the bed this season
        apply(&mut garden, Verb::AcceptPlan);
        while garden.beds[0].plantings.is_empty() {
            assert_eq!(garden.season, 2, "bed 1 was never sown");
            apply(&mut garden, Verb::EndDay);
        }
    }

    #[test]
    fn a_dig_up_is_refused_on_an_empty_bed_after_acceptance_and_during_a_season() {
        let mut garden = crate::plan::a_perennial_standing();
        let refused = |garden: &mut Garden, verb: Verb| match apply(garden, verb) {
            Outcome::Refused(why) => why,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            refused(&mut garden, Verb::DigUp { bed: 1 }),
            "Bed 2 has nothing to dig up"
        );
        apply(&mut garden, Verb::AcceptPlan);
        assert_eq!(
            refused(&mut garden, Verb::DigUp { bed: 0 }),
            "A plant is dug up before the plan is accepted"
        );
        apply(&mut garden, Verb::EndDay);
        assert_eq!(
            refused(&mut garden, Verb::DigUp { bed: 0 }),
            "A plant is dug up between seasons"
        );
        assert!(garden.beds[0].standing().is_some());
    }

    #[test]
    fn watering_and_harvesting_answer_their_needs() {
        let mut garden = garden();
        apply(&mut garden, Verb::AcceptPlan);
        let Need::Water { bed } = until(&mut garden, |need| matches!(need, Need::Water { .. }))
        else {
            unreachable!()
        };
        let watered = apply(&mut garden, Verb::Water { bed });
        let Outcome::Day(report) = watered else {
            panic!("watering is a daily verb");
        };
        assert!(!report.needs.contains(&Need::Water { bed }));
        assert!(matches!(report.events.as_slice(), [Event::Watered { mm, .. }] if *mm > 0.0));
        let again = apply(&mut garden, Verb::Water { bed });
        assert!(
            matches!(again, Outcome::Refused(ref why) if why.ends_with("was watered this morning"))
        );

        let Need::Harvest { bed, planting } =
            until(&mut garden, |need| matches!(need, Need::Harvest { .. }))
        else {
            unreachable!()
        };
        let picked = apply(&mut garden, Verb::Harvest { bed });
        let Outcome::Day(report) = picked else {
            panic!("harvesting is a daily verb");
        };
        // the verb names the bed, and the event names the planting it picked
        assert!(matches!(report.events.as_slice(),
            [Event::Ended { outcome, .. }] if outcome.kind == agv_agro::types::OutcomeKind::Harvested
                && outcome.planting_id == planting));
        assert!(
            !report
                .needs
                .iter()
                .any(|need| matches!(need, Need::Harvest { planting: id, .. } if *id == planting))
        );
        assert!(matches!(
            apply(&mut garden, Verb::Harvest { bed }),
            Outcome::Refused(ref why) if why.ends_with("has nothing growing in it")
        ));
    }

    #[test]
    fn watering_draws_the_beds_liters_from_the_barrel_and_a_short_barrel_refuses_it() {
        let mut garden = garden();
        apply(&mut garden, Verb::AcceptPlan);
        let Need::Water { bed } = until(&mut garden, |need| matches!(need, Need::Water { .. }))
        else {
            unreachable!()
        };
        // the bed's depth over its 3.0 by 1.2 m
        let (mm, liters) = garden.watering(bed);
        assert!((liters - mm * 3.6).abs() < 1e-9, "{mm} mm, {liters} L");
        // a barrel holding less refuses it, says why, and changes nothing, the minutes included
        garden.barrel.liters = 40.0;
        let before = garden.clone();
        assert_eq!(
            apply(&mut garden, Verb::Water { bed }),
            Outcome::Refused(format!(
                "The barrel has 40 L and this bed needs {} L. Rain fills it",
                liters.ceil()
            ))
        );
        assert!(garden == before);
        assert!(!legal_verbs(&garden).contains(&Verb::Water { bed }));
        // a barrel holding the bed's water gives it
        garden.barrel.liters = liters + 10.0;
        assert!(matches!(
            apply(&mut garden, Verb::Water { bed }),
            Outcome::Day(_)
        ));
        assert!((garden.barrel.liters - 10.0).abs() < 1e-9);
        assert_eq!(garden.beds[bed].watered_mm, mm);
    }

    #[test]
    fn the_legal_verbs_are_the_ones_check_accepts() {
        let garden = garden();
        let verbs = legal_verbs(&garden);
        assert!(verbs.contains(&Verb::EndDay));
        assert!(verbs.contains(&Verb::AcceptPlan));
        assert!(
            verbs
                .iter()
                .any(|verb| matches!(verb, Verb::MoveRow { .. }))
        );
        assert!(
            verbs
                .iter()
                .any(|verb| matches!(verb, Verb::ChooseOffer { .. }))
        );
        assert!(verbs.contains(&Verb::BuildBed));
        assert!(verbs.iter().all(|verb| check(&garden, verb).is_ok()));
        assert_eq!(morning(&garden).needs, garden.needs);
    }

    #[test]
    fn up_and_down_lengthen_and_shorten_the_row_within_its_limits() {
        use agv_agro::energy::{chain_options_for, pv_energy_report};
        use agv_agro::types::GroundCover;
        let kwh = |garden: &Garden| {
            let year = &garden.year;
            pv_energy_report(
                &year.site,
                std::slice::from_ref(&garden.row.array),
                &year.weather,
                &chain_options_for(&year.site, &year.weather, GroundCover::DEFAULT),
            )
            .annual_ac_kwh
        };
        let dli = |garden: &Garden, bed: usize| garden.beds[bed].light.annual_mean_dli_mol_m2_day;
        let mut garden = garden();
        assert_eq!(garden.row_columns(), 6);
        let (six_kwh, bed_2, bed_3) = (kwh(&garden), dli(&garden, 1), dli(&garden, 2));
        apply(&mut garden, Verb::AcceptPlan);
        // a seventh column makes more and reaches over bed 3's ground, south of the row's east end,
        // and the plan waits to be accepted again
        assert!(matches!(
            apply(&mut garden, Verb::ResizeRow { columns: 7 }),
            Outcome::Day(_)
        ));
        assert_eq!(garden.row_columns(), 7);
        assert_eq!(garden.row.footprint.x, 1.0, "the west edge stays");
        assert!(!garden.accepted);
        assert!(kwh(&garden) > six_kwh);
        assert!(dli(&garden, 2) < bed_3);
        // back to six, the light is as it was, and at five bed 2 comes partly out of the shade
        apply(&mut garden, Verb::ResizeRow { columns: 6 });
        assert_eq!((kwh(&garden), dli(&garden, 2)), (six_kwh, bed_3));
        apply(&mut garden, Verb::ResizeRow { columns: 5 });
        assert!(kwh(&garden) < six_kwh);
        assert!(dli(&garden, 1) > bed_2);
        // the limits, each in a sentence, and a refusal changes nothing
        for columns in [4, 3, 2] {
            apply(&mut garden, Verb::ResizeRow { columns });
        }
        let before = garden.clone();
        assert_eq!(
            apply(&mut garden, Verb::ResizeRow { columns: 1 }),
            Outcome::Refused("The row is 2 module columns at its shortest".to_owned())
        );
        assert_eq!(garden, before);
        for columns in 3..=9 {
            apply(&mut garden, Verb::ResizeRow { columns });
        }
        assert_eq!(garden.row_columns(), 9);
        assert_eq!(
            check(&garden, &Verb::ResizeRow { columns: 10 }),
            Err("The row would run off the plot's east edge. Move it west first".to_owned())
        );
        apply(&mut garden, Verb::MoveRow { x_m: 0.0 });
        apply(&mut garden, Verb::ResizeRow { columns: 10 });
        assert_eq!(garden.row_columns(), 10);
        assert_eq!(
            check(&garden, &Verb::ResizeRow { columns: 11 }),
            Err("The row is 10 module columns at its longest".to_owned())
        );
        garden.between_seasons = false;
        assert_eq!(
            check(&garden, &Verb::ResizeRow { columns: 9 }),
            Err("The row changes length between seasons".to_owned())
        );
    }

    #[test]
    fn b_builds_beds_on_the_middle_band_with_light_and_offers_up_to_eight_beside_the_row() {
        let mut garden = garden();
        assert_eq!(garden.labor_minutes, 0.0);
        let Outcome::Day(_) = apply(&mut garden, Verb::BuildBed) else {
            panic!("B builds a bed between seasons");
        };
        assert_eq!(garden.beds.len(), 7);
        let seventh = &garden.beds[6];
        assert_eq!(
            (seventh.id.as_str(), seventh.label.as_str()),
            ("bed-7", "Bed 7")
        );
        // the row stands over the band's west and middle ground, so the bed goes east of it, in
        // open sky, on the place's soil and watered by hand
        assert_eq!(
            (seventh.footprint.x, seventh.footprint.y),
            (8.0, 4.4),
            "{:?}",
            seventh.footprint
        );
        assert!(!garden.row.footprint.overlaps(&seventh.footprint));
        assert!(garden.plot.contains(&seventh.footprint));
        assert_eq!(seventh.soil, garden.place.site.soil);
        assert!(!seventh.drip() && seventh.irrigated());
        assert!(seventh.light.annual_mean_dli_mol_m2_day > 0.0);
        assert_eq!(
            seventh.light.annual_mean_dli_mol_m2_day,
            garden.beds[2].light.annual_mean_dli_mol_m2_day,
            "bed 3 stands in open sky too"
        );
        assert_eq!(garden.plan.beds.len(), 7);
        assert!(
            !garden.plan.beds[6].offers.is_empty(),
            "the plan offers it crops"
        );
        assert_eq!(garden.labor_minutes, labor::BUILD_BED_MINUTES);
        // the row now stands over all the ground left, which a refusal says and costs nothing
        let before = garden.clone();
        assert_eq!(
            apply(&mut garden, Verb::BuildBed),
            Outcome::Refused(
                "The row stands over the ground left for a bed. Move it or shorten it first"
                    .to_owned()
            )
        );
        assert_eq!(garden, before);
        // the row can't stand over the new bed either
        assert!(matches!(
            apply(&mut garden, Verb::MoveRow { x_m: 2.0 }),
            Outcome::Refused(ref why) if why == "The row would stand over Bed 7"
        ));
        // the row shortened to two columns stands over the band's west spot alone, so B builds an
        // eighth bed on the middle one, and then the row stands over the one spot left, which no
        // move or length frees
        for columns in (ROW_COLUMNS_MIN..crate::garden::ROW_MODULE_COLUMNS).rev() {
            assert!(matches!(
                apply(&mut garden, Verb::ResizeRow { columns }),
                Outcome::Day(_)
            ));
        }
        let Outcome::Day(_) = apply(&mut garden, Verb::BuildBed) else {
            panic!("B builds an eighth bed beside the shortened row");
        };
        assert_eq!(garden.beds.len(), 8);
        assert_eq!(garden.beds[7].footprint.x, 4.5);
        assert_eq!(garden.labor_minutes, 2.0 * labor::BUILD_BED_MINUTES);
        assert!(garden.full_beside_the_row());
        let before = garden.clone();
        assert_eq!(
            apply(&mut garden, Verb::BuildBed),
            Outcome::Refused(
                "The plot holds 8 beds beside the row, and all 8 are built".to_owned()
            )
        );
        assert_eq!(garden, before);
        // the digit keys' limit holds a ninth bed, built where the row stands for the test's
        // sake, and refuses a tenth
        garden.build_bed(crate::footprint::Footprint {
            x: 1.0,
            y: 4.4,
            width: 3.0,
            length: 1.2,
        });
        assert_eq!(garden.beds.len(), 9);
        assert_eq!(garden.next_bed(), None);
        assert_eq!(
            check(&garden, &Verb::BuildBed),
            Err("The plot holds 9 beds, and all 9 are built".to_owned())
        );
        // and a season under way refuses it first
        garden.between_seasons = false;
        assert_eq!(
            check(&garden, &Verb::BuildBed),
            Err("A bed is built between seasons".to_owned())
        );
    }
}
