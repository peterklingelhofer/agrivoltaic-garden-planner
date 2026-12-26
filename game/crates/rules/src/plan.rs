//! The plan on offer: the planner's own ranking for this place and this light (DESIGN.md 4.1,
//! decision 28), through `agv_agro::recommend::auto_recommend` on the typical year, as the planner
//! recommends.
//!
//! Each bed is offered the first `OFFERS_PER_BED` crops of its ranking that pass, have a sowing
//! window inside the year and a harvest after it, fit the bed at catalog spacing, and that the
//! ground takes, except that the third is a perennial that does all of that, where one does and
//! the first two are annuals: the best-scoring fruit whose card carries a watercolor, else the
//! best-scoring perennial (`bed_offers`). The accepted plan sows a perennial only where the player
//! chose it (`BedPlan::sows`). A bed a perennial stands in is offered nothing,
//! and `Garden::standing_line` says what stands there, until it's dug up. Where the ranking's
//! scores tie it orders the crops by id, so the game draws their order from the garden's seed
//! instead (`drawn`). The pipeline reads no rotation history (its `history_for` is empty by
//! design), so the game puts each crop through the ground's rotation on the real history first,
//! the rule a sowing meets in `day::sow`, and offers the next crop of the ranking in place of one
//! the ground refuses. A sowing becomes a `Planting` the way
//! `derivePlanting` in `src/recommend/planting.ts` derives one, a step the Rust port doesn't hold
//! yet. The game simplifies the planner by keeping each sowing's harvest inside one calendar year,
//! since a season is one measured year and the next season draws its own. A perennial stands on
//! from one season into the next, and each later season's picking window is that year's
//! (`day::winter`).
//!
//! Before anything is sown, `Garden::pest_line` reads the garden as the plan would first fill it
//! and names the beds whose harvests the pests could take a tenth or more of, from the season's own
//! pest figures

use agv_agro::calendar::{
    CalendarBasis, CropCalendar, PlantingMethod, indoor_raising_days, short_day_harvest_lag,
};
use agv_agro::clock::{forward_days, wrap_day_of_year};
use agv_agro::recommend::{
    AutoRecommendInput, CropPlan, GardenPlan, auto_recommend, family_lookup,
};
use agv_agro::simulation::{
    code_of, crowding_of, heat_ratio, percent, pest_yield_loss, unit, untreated_pressure,
};
use agv_agro::stages::{assign_canopy_tier, is_perennial};
use agv_agro::types::{
    BedLight, Crop, Planting, PlantingRole, PvArray, RecommendationVerdict, Spacing,
};
use serde::{Deserialize, Serialize};

use crate::boundary::PestLoss;
use crate::day::rotation_refusal;
use crate::garden::{DAYS_PER_SEASON, Garden};
use crate::library::Library;
use crate::light::bed_light;

/// How many crops the plan offers each bed, in its ranking's order
pub const OFFERS_PER_BED: usize = 3;

/// The share of a harvest at which the plan page names the pests: a tenth, the game's own line
const NAMED_LOSS: f64 = 0.1;

/// The crops on offer for each bed this season
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The season the plan is for
    pub season: u32,
    /// In the order of the garden's beds
    pub beds: Vec<BedPlan>,
}

/// One bed's offers, best first
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BedPlan {
    pub bed_id: String,
    pub offers: Vec<Offer>,
    /// The player chose the first offer, so it sows before the others, which follow it as
    /// successions
    pub chosen: bool,
}

/// One crop on offer for a bed, with the dates the planner's calendar gives it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub crop_id: String,
    /// The crop's first common name
    pub label: String,
    /// The plan's score, the pipeline's times how surely the calendar delivers
    pub score: f64,
    /// `true` for a recommended crop and `false` for a marginal one
    pub recommended: bool,
    /// How the first sowing goes in: started indoors, or sown where it grows
    pub method: PlantingMethod,
    /// The calendar's sowing day, a day of the year
    pub sow_day: f64,
    /// The first and last day the first sowing can go in
    pub earliest: f64,
    pub latest: f64,
    /// Days under cover before a seedling goes into the bed, 0 for a crop sown in place
    pub raising_days: f64,
    /// The harvest of a sowing on `sow_day`
    pub harvest_start_day: f64,
    pub harvest_end_day: f64,
    pub calendar: CropCalendar,
}

impl Offer {
    /// Whether a sowing can go in on this day of the year
    pub fn sows_on(&self, day: f64) -> bool {
        day >= self.earliest && day <= self.latest
    }
}

impl BedPlan {
    /// The offer of this crop moves to the front of the bed's offers, the others keeping their
    /// order behind it, and the player has chosen it. A crop that isn't on offer changes nothing
    pub(crate) fn choose(&mut self, crop_id: &str) {
        if let Some(at) = self
            .offers
            .iter()
            .position(|offer| offer.crop_id == crop_id)
        {
            self.offers[..=at].rotate_right(1);
            self.chosen = true;
        }
    }

    /// Whether the accepted plan sows this offer: an annual, or a perennial the player chose as
    /// the bed's first crop. A perennial holds its bed for every season after, so the plan sows
    /// one only where the player chose it
    pub(crate) fn sows(&self, library: &Library, offer: &Offer) -> bool {
        let chosen = self.chosen
            && self
                .offers
                .first()
                .is_some_and(|first| first.crop_id == offer.crop_id);
        chosen || !library.crop(&offer.crop_id).is_some_and(is_perennial)
    }
}

/// The offer the accepted plan sows in a bed on this day of the year, `None` where it sows nothing.
/// A first offer the player chose goes first, and until it's tried or its window closes the bed
/// waits for it. Otherwise it's the untried offer whose window is open, earliest sowing day first,
/// of those the plan sows (`BedPlan::sows`)
pub(crate) fn next_sowing<'p>(
    library: &Library,
    plan: &'p BedPlan,
    tried: &[String],
    today: f64,
) -> Option<&'p Offer> {
    let untried = |offer: &&Offer| !tried.contains(&offer.crop_id);
    let chosen = plan
        .offers
        .first()
        .filter(untried)
        .filter(|first| plan.chosen && first.latest >= today);
    match chosen {
        Some(first) => Some(first).filter(|first| first.sows_on(today)),
        None => plan
            .offers
            .iter()
            .filter(untried)
            .filter(|offer| offer.sows_on(today) && plan.sows(library, offer))
            .min_by(|a, b| a.sow_day.total_cmp(&b.sow_day)),
    }
}

/// The beds of one family that the plan page names, with the family's share of the garden's green
/// area and the share of each of their harvests the pests could take
struct Crowded<'g> {
    family: &'g str,
    share: f64,
    loss: f64,
    beds: Vec<usize>,
    crops: Vec<&'g str>,
}

impl Garden {
    /// The plan page's line on pests between seasons: the beds whose harvests the pests could take
    /// a tenth or more of, why, and what lowers it, `None` where no bed's could. It reads the garden
    /// as the accepted plan would first fill it, each bed holding what stands in it or the offer the
    /// plan sows there first, before the ground's gates, which refuse almost nothing the plan
    /// offers. A bed's untreated pressure is the season's: the share of the garden's green area in
    /// its crop's family times the year's degree-days above 10 °C over the typical year's, at most
    /// 1, and the share of a harvest that costs is the season's scale, which the line declares as
    /// the planner's own estimate. The year's heat is said once, closing the last family's
    /// sentence, as in "Beds 1, 3 and 4 start with arugula, kale and bok choy, all Brassicaceae,
    /// 50% of the garden's green area, so pests could take 22% of each harvest there this year,
    /// which has 1.11 times the typical year's degree-days above 10 °C. Starting one of those beds
    /// with a family no other bed grows lowers it. The pest figure is the planner's own estimate,
    /// since no published figure exists"
    pub fn pest_line(&self) -> Option<String> {
        if !self.between_seasons {
            return None;
        }
        let mut plot = self.planner_plot();
        for (index, bed) in plot.beds.iter_mut().enumerate() {
            let Some(plan) = self
                .plan
                .beds
                .get(index)
                .filter(|_| bed.plantings.is_empty())
            else {
                continue;
            };
            let tried = &self.beds[index].tried;
            let first = (self.day..=DAYS_PER_SEASON).find_map(|day| {
                next_sowing(&self.library, plan, tried, f64::from(day)).map(|offer| (offer, day))
            });
            bed.plantings.extend(first.and_then(|(offer, day)| {
                let crop = self.library.crop(&offer.crop_id)?;
                let arrays = std::slice::from_ref(&self.row.array);
                sowing_of(offer, crop, &bed.id, bed.area_m2, arrays, day).ok()
            }));
        }
        let family_of = family_lookup(&self.library.crops);
        let ratio = heat_ratio(&self.year.site, &self.place.site);
        let mut crowded: Vec<Crowded> = Vec::new();
        for (index, bed) in plot.beds.iter().enumerate() {
            let Some(crop) = bed
                .plantings
                .first()
                .and_then(|planting| self.library.crop(&planting.crop_id))
            else {
                continue;
            };
            let family = crop.taxonomy.family.as_str();
            let share = crowding_of(&plot, family, &family_of).crowding;
            let loss = pest_yield_loss(untreated_pressure(share, ratio));
            if loss < NAMED_LOSS {
                continue;
            }
            match crowded.iter_mut().find(|group| group.family == family) {
                Some(group) => {
                    group.beds.push(index);
                    if !group.crops.contains(&crop.label()) {
                        group.crops.push(crop.label());
                    }
                }
                None => crowded.push(Crowded {
                    family,
                    share,
                    loss,
                    beds: vec![index],
                    crops: vec![crop.label()],
                }),
            }
        }
        if crowded.is_empty() {
            return None;
        }
        let mut sentences = Vec::new();
        for (at, group) in crowded.iter().enumerate() {
            let numbers: Vec<String> = group.beds.iter().map(|bed| (bed + 1).to_string()).collect();
            let (beds, start) = match numbers.as_slice() {
                [one] => (format!("Bed {one}"), "starts"),
                _ => (format!("Beds {}", and_list(&numbers)), "start"),
            };
            // one crop keeps "in the family", since "tomato, Solanaceae" reads as two crops
            let family = match group.crops.len() {
                1 => format!("in the family {}", group.family),
                2 => format!("both {}", group.family),
                _ => format!("all {}", group.family),
            };
            let heat = if at + 1 == crowded.len() {
                format!(
                    " this year, which has {ratio:.2} times the typical year's degree-days above 10 °C"
                )
            } else {
                String::new()
            };
            sentences.push(format!(
                "{beds} {start} with {}, {family}, {} of the garden's green area, so pests could take {} of each harvest there{heat}",
                and_list(&group.crops),
                percent(group.share),
                percent(group.loss),
            ));
        }
        // a lone bed's share is its own bed over the green ones, which another family keeps
        if crowded.iter().any(|group| group.beds.len() > 1) {
            sentences.push(
                "Starting one of those beds with a family no other bed grows lowers it".to_owned(),
            );
        }
        sentences.push(PestLoss::NOTE.to_owned());
        Some(sentences.join(". "))
    }
}

/// "kale", "kale and turnip" or "arugula, kale and turnip"
fn and_list<T: AsRef<str>>(items: &[T]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => {
            let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", rest.join(", "), last.as_ref())
        }
    }
}

/// The plan for the garden's beds under the light the typical year gives them where the row
/// stands now
pub(crate) fn plan_for(garden: &Garden) -> Plan {
    let planned = recommend(garden);
    let library = &garden.library;
    let perennial = |crop_plan: &&CropPlan| {
        library
            .crop(&crop_plan.recommendation.crop_id)
            .is_some_and(is_perennial)
    };
    Plan {
        season: garden.season,
        beds: planned
            .beds
            .iter()
            .zip(&garden.beds)
            .enumerate()
            .map(|(index, (bed_plan, bed))| {
                let passing = |crop_plan: &CropPlan| {
                    let crop = library.crop(&crop_plan.recommendation.crop_id)?;
                    let offer = offer_of(crop_plan, crop, bed.footprint.area())?;
                    rotation_refusal(garden, index, crop)
                        .is_none()
                        .then_some(offer)
                };
                let ranked = &bed_plan.ranked;
                BedPlan {
                    bed_id: bed_plan.bed_id.clone(),
                    offers: if bed.is_empty() {
                        bed_offers(
                            ranked.iter().filter_map(&passing),
                            ranked
                                .iter()
                                .filter(perennial)
                                .filter_map(&passing)
                                .collect(),
                            |offer| library.watercolor_for(&offer.crop_id).is_some(),
                            garden.seed,
                            garden.season,
                            index,
                        )
                    } else {
                        Vec::new()
                    },
                    chosen: false,
                }
            })
            .collect(),
    }
}

/// A bed's offers: the first `OFFERS_PER_BED` of its passing offers as `drawn` draws them, with a
/// passing perennial third where the first two are annuals and one passes, so a player who wants a
/// crop that stands over the seasons can choose one. The third is the best-scoring fruit, a
/// perennial whose card carries a watercolor (`painted`), where one passes, ahead of any other
/// perennial however it scores, and the best-scoring of the others where none does. `perennials`
/// are in the ranking's order, and a tie at the best is drawn as the offers' ties are
fn bed_offers(
    passing: impl Iterator<Item = Offer>,
    perennials: Vec<Offer>,
    painted: impl Fn(&Offer) -> bool,
    seed: u32,
    season: u32,
    index: usize,
) -> Vec<Offer> {
    let mut offers = drawn(passing, seed, season, index);
    let perennial = |offer: &Offer| perennials.iter().any(|each| each.crop_id == offer.crop_id);
    if offers.iter().take(OFFERS_PER_BED - 1).any(perennial) {
        return offers;
    }
    let best_of = |offers: Vec<Offer>| {
        drawn(offers.into_iter(), seed, season, index)
            .into_iter()
            .next()
    };
    let (fruit, others): (Vec<Offer>, Vec<Offer>) = perennials.into_iter().partition(painted);
    if let (Some(third), Some(best)) = (
        offers.get_mut(OFFERS_PER_BED - 1),
        best_of(fruit).or_else(|| best_of(others)),
    ) {
        *third = best;
    }
    offers
}

/// The planner's ranking for each bed under the typical year's light where the row stands now
fn recommend(garden: &Garden) -> GardenPlan {
    let plot = garden.planner_plot();
    let lights: Vec<BedLight> = garden
        .beds
        .iter()
        .map(|bed| {
            bed_light(
                &bed.id,
                &garden.typical_tiles,
                garden.row.shares(&bed.footprint),
            )
        })
        .collect();
    let library = &garden.library;
    auto_recommend(&AutoRecommendInput {
        site: &garden.place.site,
        plot: &plot,
        bed_light: &lights,
        catalog: &library.crops,
        companion_rules: &library.companions.rules,
        rotation_constraints: &library.companions.rotation,
        functional_groups: &library.companions.functional_groups,
        frost_percentile: None,
        weights: None,
        preferred_crop_ids: &[],
        wildlife: None,
        native_ranges: &library.native_ranges,
    })
}

/// The offer a bed's ranking makes of a crop wherever the crop ranks, before the ground's rotation
/// is read, so a test can sow any crop the ranking passes
#[cfg(test)]
pub(crate) fn offer_for(garden: &Garden, index: usize, crop_id: &str) -> Option<Offer> {
    let planned = recommend(garden);
    let crop_plan = planned
        .beds
        .get(index)?
        .ranked
        .iter()
        .find(|plan| plan.recommendation.crop_id == crop_id)?;
    offer_of(
        crop_plan,
        garden.library.crop(crop_id)?,
        garden.beds[index].footprint.area(),
    )
}

/// Amherst on season 2's first morning, the strawberry bed 1 was offered third in season 1 chosen
/// first, the plan accepted and the season run with nobody tending, so the strawberry stands on in
/// bed 1
#[cfg(test)]
pub(crate) fn a_perennial_standing() -> Garden {
    use crate::verbs::{Verb, apply};
    let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
    let crop_id = garden.plan.beds[0].offers[OFFERS_PER_BED - 1]
        .crop_id
        .clone();
    apply(&mut garden, Verb::ChooseOffer { bed: 0, crop_id });
    apply(&mut garden, Verb::AcceptPlan);
    while garden.season == 1 {
        apply(&mut garden, Verb::EndDay);
    }
    garden
}

/// The first `OFFERS_PER_BED` of a bed's passing offers, with each run of offers whose verdict and
/// score tie in a seeded order in place of the ranking's order by id. Offers whose scores differ
/// keep the ranking's order. The draw is `unit(seed, season, code)`, as a season's year is drawn,
/// with the code of the bed's index and the crop's id as its third integer, so one seed always
/// gives one plan and each bed draws its own order
fn drawn(passing: impl Iterator<Item = Offer>, seed: u32, season: u32, index: usize) -> Vec<Offer> {
    let tie = |a: &Offer, b: &Offer| a.recommended == b.recommended && a.score == b.score;
    // the first three, and every later one tied with the third, so the draw reaches the whole tie
    let mut offers: Vec<Offer> = Vec::new();
    for offer in passing {
        if offers.len() >= OFFERS_PER_BED && !tie(&offers[OFFERS_PER_BED - 1], &offer) {
            break;
        }
        offers.push(offer);
    }
    let draw = |offer: &Offer| {
        unit(
            seed as i32,
            season as i32,
            code_of(&format!("{index}:{}", offer.crop_id)),
        )
    };
    for run in offers.chunk_by_mut(tie) {
        run.sort_by(|a, b| draw(a).total_cmp(&draw(b)));
    }
    offers.truncate(OFFERS_PER_BED);
    offers
}

/// An offer for a crop the pipeline passed, `None` where it can't be planted inside one year
fn offer_of(plan: &CropPlan, crop: &Crop, bed_area_m2: f64) -> Option<Offer> {
    if plan.score <= 0.0 {
        return None;
    }
    let recommended = match plan.recommendation.outcome {
        RecommendationVerdict::Recommended { .. } => true,
        RecommendationVerdict::Marginal { .. } => false,
        RecommendationVerdict::Excluded { .. } => return None,
    };
    let first = plan.calendar.plantings.first()?;
    if first.earliest > first.latest {
        return None;
    }
    plant_count(&crop.spacing, bed_area_m2)?;
    let (harvest_start_day, harvest_end_day) =
        harvest_inside_the_year(crop, &plan.calendar, first.recommended, first.recommended)?;
    Some(Offer {
        crop_id: crop.id.clone(),
        label: crop.label().to_owned(),
        score: plan.score,
        recommended,
        method: first.method,
        sow_day: first.recommended,
        earliest: first.earliest,
        latest: first.latest,
        raising_days: if first.method == PlantingMethod::StartIndoors {
            indoor_raising_days(crop.dli_class)
        } else {
            0.0
        },
        harvest_start_day,
        harvest_end_day,
        calendar: plan.calendar.clone(),
    })
}

/// `harvestDaysFrom` in `src/recommend/planting.ts`: the harvest of a sowing on `sow_day`, counted
/// by the calendar's own rule. An annual keeps the calendar's lag from its sowing `calendar_sow`, a
/// short-day crop is dated by its run of short days, and a perennial's picking season is the
/// calendar's, starting on the sowing where that falls inside it
pub fn harvest_days_from(
    crop: &Crop,
    calendar: &CropCalendar,
    calendar_sow: f64,
    sow_day: f64,
) -> (f64, f64) {
    let harvest = &calendar.harvest;
    let perennial = crop.thermal.is_none();
    let sow_inside_harvest =
        forward_days(harvest.start, sow_day) <= forward_days(harvest.start, harvest.end);
    let short_days = match harvest.basis {
        CalendarBasis::DayLength {
            latitude_deg,
            maturity_days,
            ..
        } => short_day_harvest_lag(crop, latitude_deg, sow_day, maturity_days),
        _ => None,
    };
    let start = if perennial {
        if sow_inside_harvest {
            sow_day
        } else {
            harvest.start
        }
    } else {
        wrap_day_of_year(
            sow_day
                + short_days.map_or_else(
                    || forward_days(calendar_sow, harvest.start),
                    |lag| lag.lag_days,
                ),
        )
    };
    let end = if perennial {
        harvest.end
    } else {
        wrap_day_of_year(match short_days {
            None => sow_day + forward_days(calendar_sow, harvest.end),
            Some(_) => start + forward_days(harvest.start, harvest.end),
        })
    };
    (start, end)
}

/// The harvest of a sowing on `sow_day` where it comes after the sowing and inside the same year,
/// and where an annual reaches its harvest before the harvest ends, as `derivePlanting` asks
fn harvest_inside_the_year(
    crop: &Crop,
    calendar: &CropCalendar,
    calendar_sow: f64,
    sow_day: f64,
) -> Option<(f64, f64)> {
    let (start, end) = harvest_days_from(crop, calendar, calendar_sow, sow_day);
    let annual_too_late =
        crop.thermal.is_some() && forward_days(sow_day, start) > forward_days(sow_day, end);
    (start >= sow_day && end >= start && !annual_too_late).then_some((start, end))
}

/// `plantingDensity`'s count: the bed's area over the area one plant takes at catalog spacing,
/// equidistant where the catalog gives it and in-row by between-rows otherwise. `None` where the
/// catalog gives no usable spacing or not one plant fits
pub fn plant_count(spacing: &Spacing, bed_area_m2: f64) -> Option<u32> {
    let usable = |value: f64| value.is_finite() && value > 0.0;
    let area_per_plant_m2 = if usable(spacing.equidistant_cm) {
        (spacing.equidistant_cm / 100.0).powi(2)
    } else if usable(spacing.in_row_cm) && usable(spacing.between_rows_cm) {
        (spacing.in_row_cm / 100.0) * (spacing.between_rows_cm / 100.0)
    } else {
        return None;
    };
    let count = (bed_area_m2 / area_per_plant_m2).floor();
    (usable(bed_area_m2) && count >= 1.0).then_some(count as u32)
}

/// A sowing of an offer on `day`, as `derivePlanting` builds a `Planting`: its id from the bed, the
/// crop and the sowing day, its harvest from the calendar's rule, its count filling the bed and
/// its canopy tier against the row. `Err` says why the day won't do
pub fn sowing_of(
    offer: &Offer,
    crop: &Crop,
    bed_id: &str,
    bed_area_m2: f64,
    arrays: &[PvArray],
    day: u32,
) -> Result<Planting, String> {
    let sow_day = f64::from(day);
    if !offer.sows_on(sow_day) {
        return Err(format!(
            "{} is sown from {} to {}",
            offer.label,
            agv_agro::clock::day_label(offer.earliest),
            agv_agro::clock::day_label(offer.latest),
        ));
    }
    let Some((harvest_start_day, harvest_end_day)) =
        harvest_inside_the_year(crop, &offer.calendar, offer.sow_day, sow_day)
    else {
        return Err(format!(
            "{} sown today wouldn't finish its harvest this year",
            offer.label
        ));
    };
    let plant_count = plant_count(&crop.spacing, bed_area_m2)
        .ok_or_else(|| format!("{} doesn't fit this bed at catalog spacing", offer.label))?;
    Ok(Planting {
        id: format!("{bed_id}:{}:{day}", crop.id),
        bed_id: bed_id.to_owned(),
        crop_id: crop.id.clone(),
        cultivar_id: None,
        role: crop.role.unwrap_or(PlantingRole::TargetCrop),
        tier: assign_canopy_tier(crop, arrays),
        sow_day,
        harvest_start_day,
        harvest_end_day,
        plant_count,
        // the page's mark for a day typed over the calendar's, which the game has no use for
        sow_typed: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    fn spacing(equidistant_cm: f64, in_row_cm: f64, between_rows_cm: f64) -> Spacing {
        Spacing {
            in_row_cm,
            between_rows_cm,
            equidistant_cm,
        }
    }

    #[test]
    fn a_bed_holds_as_many_plants_as_its_spacing_allows() {
        // 30 cm apart, 0.09 m2 a plant, 40 in a 3.6 m2 bed
        assert_eq!(plant_count(&spacing(30.0, 0.0, 0.0), 3.6), Some(40));
        // in-row by between-rows where no equidistant figure is given
        assert_eq!(plant_count(&spacing(0.0, 20.0, 50.0), 3.6), Some(36));
        assert_eq!(plant_count(&spacing(0.0, 0.0, 0.0), 3.6), None);
        // one tree 3 m apart doesn't fit 3.6 m2
        assert_eq!(plant_count(&spacing(300.0, 0.0, 0.0), 3.6), None);
    }

    fn offered(plan: &Plan, bed: usize) -> Vec<String> {
        plan.beds[bed]
            .offers
            .iter()
            .map(|offer| offer.crop_id.clone())
            .collect()
    }

    #[test]
    fn the_plan_offers_nothing_the_ground_refuses_and_keeps_three_offers() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // arugula stood in bed 1 last season, and the ground remembers its family
        garden.season = 2;
        let forgetful = plan_for(&garden);
        garden.history.push(agv_agro::types::SeasonRecord {
            season: 1,
            year: Some(2022),
            bed_id: "bed-1".to_owned(),
            crop_id: "arugula".to_owned(),
            harvested: true,
        });
        let plan = plan_for(&garden);
        assert_eq!(plan.beds[0].offers.len(), OFFERS_PER_BED);
        let family = |id: &str| {
            garden
                .library
                .crop(id)
                .map(|crop| crop.taxonomy.family.clone())
        };
        let arugula = family("arugula");
        assert!(offered(&plan, 0).iter().all(|id| family(id) != arugula));
        // the next bed's ground remembers nothing, so its offers stand
        assert_eq!(offered(&plan, 1), offered(&forgetful, 1));
    }

    #[test]
    fn tied_crops_are_drawn_from_the_seed_and_each_bed_draws_its_own() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // beds 1, 2, 3 and 6 rank the same crops, 86 of them tied at the head, and beds 4 and 5
        // tie 42, so the ranking's order by id would offer the open and front beds arugula,
        // barley and basil
        let mut lists: Vec<Vec<String>> = (0..6).map(|bed| offered(&garden.plan, bed)).collect();
        assert!(lists.iter().all(|list| list.len() == OFFERS_PER_BED));
        lists.sort();
        lists.dedup();
        assert_eq!(lists.len(), 6, "each bed draws its own offers");
        // one seed gives one plan, and another seed or another season draws another
        assert_eq!(plan_for(&garden), garden.plan);
        let mut other = garden.clone();
        other.seed += 1;
        assert_ne!(plan_for(&other).beds, garden.plan.beds);
        other.seed = garden.seed;
        other.season = 2;
        assert_ne!(plan_for(&other).beds, garden.plan.beds);
    }

    #[test]
    fn the_draw_orders_only_the_offers_whose_scores_tie() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let template = garden.plan.beds[0].offers[0].clone();
        let offer = |id: &str, score: f64, recommended: bool| Offer {
            crop_id: id.to_owned(),
            score,
            recommended,
            ..template.clone()
        };
        // a clear best, a recommended tie of three, then a marginal tie of two at the same score
        let ranked = [
            offer("best", 0.9, true),
            offer("tie-a", 0.75, true),
            offer("tie-b", 0.75, true),
            offer("tie-c", 0.75, true),
            offer("marginal-a", 0.75, false),
            offer("marginal-b", 0.75, false),
        ];
        let ids = |offers: &[Offer], season: u32| -> Vec<String> {
            drawn(offers.iter().cloned(), garden.seed, season, 0)
                .into_iter()
                .map(|offer| offer.crop_id)
                .collect()
        };
        let mut seconds = std::collections::BTreeSet::new();
        let mut thirds = std::collections::BTreeSet::new();
        for season in 1..=20 {
            let all = ids(&ranked, season);
            assert_eq!(all.len(), OFFERS_PER_BED);
            assert_eq!(all[0], "best", "a higher score keeps its place");
            assert!(all[1..].iter().all(|id| id.starts_with("tie-")), "{all:?}");
            seconds.insert(all[1].clone());
            // past the cut a tie still reaches its later members, and a marginal crop never moves
            // ahead of a recommended one at the same score
            let tail = ids(&ranked[2..], season);
            assert!(
                tail[..2].iter().all(|id| id.starts_with("tie-")),
                "{tail:?}"
            );
            thirds.insert(tail[2].clone());
        }
        assert_eq!(
            seconds.len(),
            3,
            "each crop of the tie comes second in some season"
        );
        assert_eq!(
            thirds.len(),
            2,
            "either marginal crop comes third in some season"
        );
    }

    fn perennial(garden: &Garden, id: &str) -> bool {
        garden.library.crop(id).is_some_and(is_perennial)
    }

    #[test]
    fn the_third_offer_is_the_best_scoring_fruit_with_a_watercolor_else_the_best_perennial() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // no perennial carries a thermal figure, so the calendar keeps 0.9 of each one's score.
        // Strawberry, the one fruit with a watercolor that passes here, scores 0.6196 in the open
        // and front beds, below the 0.6371 the best of the other perennials tie at, and comes third
        // there all the same. The light of the back beds, 4 and 5, stops it, so they offer the
        // best-scoring of the others
        let planned = recommend(&garden);
        let painted = |offer: &Offer| garden.library.watercolor_for(&offer.crop_id).is_some();
        for (index, plan) in garden.plan.beds.iter().enumerate() {
            let offers = &plan.offers;
            assert_eq!(offers.len(), OFFERS_PER_BED);
            assert!(
                !offers[..2]
                    .iter()
                    .any(|offer| perennial(&garden, &offer.crop_id))
            );
            let area = garden.beds[index].footprint.area();
            let passing: Vec<Offer> = planned.beds[index]
                .ranked
                .iter()
                .filter_map(|plan| {
                    let crop = garden
                        .library
                        .crop(&plan.recommendation.crop_id)
                        .filter(|crop| is_perennial(crop))?;
                    offer_of(plan, crop, area)
                })
                .collect();
            let best = passing.iter().map(|offer| offer.score).fold(0.0, f64::max);
            let third = &offers[2];
            if matches!(index, 3 | 4) {
                assert!(!passing.iter().any(painted), "bed {}", index + 1);
                assert!(perennial(&garden, &third.crop_id));
                assert_eq!(third.score, best, "bed {}", index + 1);
            } else {
                assert_eq!(third.crop_id, "strawberry", "bed {}", index + 1);
                assert!(third.score < best);
            }
        }
    }

    #[test]
    fn a_bed_where_no_perennial_passes_keeps_three_annuals() {
        // winters at -60 °C, past every perennial's cold limit, which no annual stands through.
        // Taro and moringa carry no cold limit, so they pass the open and front beds, and the
        // light of the back beds, 4 and 5, stops them there
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        for rating in &mut garden.place.site.hardiness {
            if let agv_agro::types::HardinessRating::Usda2023 {
                extreme_min_temp_c, ..
            } = rating
            {
                *extreme_min_temp_c = -60.0;
            }
        }
        let plan = plan_for(&garden);
        for (index, (bed, before)) in plan.beds.iter().zip(&garden.plan.beds).enumerate() {
            assert_eq!(bed.offers.len(), OFFERS_PER_BED);
            assert_eq!(bed.offers[..2], before.offers[..2]);
            let third = &bed.offers[2].crop_id;
            if matches!(index, 3 | 4) {
                assert!(!perennial(&garden, third), "bed {}: {third}", index + 1);
            } else {
                assert_eq!(third, "taro", "bed {}", index + 1);
            }
        }
        // and a perennial among the draw's first two leaves the draw's third
        let template = garden.plan.beds[0].offers[0].clone();
        let offer = |id: &str| Offer {
            crop_id: id.to_owned(),
            ..template.clone()
        };
        let tied = [offer("a"), offer("b"), offer("c"), offer("d")];
        let draw = drawn(tied.iter().cloned(), garden.seed, 1, 0);
        let first_perennial = vec![draw[0].clone(), offer("d")];
        assert_eq!(
            bed_offers(
                tied.iter().cloned(),
                first_perennial,
                |_| true,
                garden.seed,
                1,
                0
            ),
            draw
        );
    }

    #[test]
    fn a_chosen_perennial_stands_into_season_two_with_its_card_and_no_bed_gets_one_unchosen() {
        let garden = a_perennial_standing();
        let standing = garden.beds[0]
            .standing()
            .expect("the chosen perennial stands on into season 2");
        assert_eq!(standing.planting.crop_id, "strawberry");
        assert_eq!(standing.seasons_stood, 1);
        assert!(garden.unlocked_cards().contains(&"strawberry"));
        assert!(garden.plan.beds[0].offers.is_empty());
        // the plan sowed the other beds' perennials in none of them, since nobody chose them
        assert!(garden.beds[1..].iter().all(|bed| bed.is_empty()));
        assert!(
            garden
                .history
                .iter()
                .all(|record| record.bed_id == "bed-1" || !perennial(&garden, &record.crop_id))
        );
    }

    /// A garden whose beds each offer one crop, in Amherst's hottest measured year, 2016, with
    /// 1.11 times the typical year's degree-days above 10 °C
    fn first_crops_in_a_hot_year(crops: [&str; 6]) -> Garden {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        for (bed, crop_id) in crops.into_iter().enumerate() {
            let offer = offer_for(&garden, bed, crop_id)
                .unwrap_or_else(|| panic!("the ranking passes {crop_id} for bed {}", bed + 1));
            garden.plan.beds[bed].offers = vec![offer];
        }
        let (year, weather) = garden
            .place
            .years
            .iter()
            .find(|(year, _)| *year == 2016)
            .expect("2016 is a measured year");
        garden.year =
            agv_agro::simulation::measured_season_year(&garden.place.site, *year, weather);
        garden
    }

    #[test]
    fn three_beds_of_one_family_in_a_hot_year_put_the_pests_on_the_plan_page() {
        let mut garden = first_crops_in_a_hot_year([
            "arugula", "basil", "kale", "bok-choy", "spinach", "carrot",
        ]);
        let note = PestLoss::NOTE;
        assert_eq!(
            garden.pest_line(),
            Some(format!(
                "Beds 1, 3 and 4 start with arugula, kale and bok choy, all Brassicaceae, 50% of \
                 the garden's green area, so pests could take 22% of each harvest there this \
                 year, which has 1.11 times the typical year's degree-days above 10 °C. Starting \
                 one of those beds with a family no other bed grows lowers it. {note}"
            ))
        );
        // leek, a family no other bed grows, chosen first in bed 3 leaves two beds of the family
        let leek = offer_for(&garden, 2, "leek").expect("the ranking passes leek for bed 3");
        garden.plan.beds[2].offers.push(leek);
        crate::verbs::apply(
            &mut garden,
            crate::verbs::Verb::ChooseOffer {
                bed: 2,
                crop_id: "leek".to_owned(),
            },
        );
        assert!(garden.pest_line().is_some_and(|line| line.contains(
            "Beds 1 and 4 start with arugula and bok choy, \
                     both Brassicaceae, 33% of the garden's green area, so pests could take 15% \
                     of each harvest there this year, which has 1.11 times"
        )));
        // once the season runs, the plan page and its line are gone
        garden.between_seasons = false;
        assert_eq!(garden.pest_line(), None);
    }

    #[test]
    fn two_families_on_the_plan_page_share_one_closing_clause_on_the_years_heat() {
        // tomato in beds 2 and 6 is one crop, which keeps "in the family"
        let garden = first_crops_in_a_hot_year([
            "arugula",
            "tomato",
            "kale",
            "field-pea",
            "spinach",
            "tomato",
        ]);
        let note = PestLoss::NOTE;
        assert_eq!(
            garden.pest_line(),
            Some(format!(
                "Beds 1 and 3 start with arugula and kale, both Brassicaceae, 33% of the \
                 garden's green area, so pests could take 15% of each harvest there. Beds 2 and 6 \
                 start with tomato, in the family Solanaceae, 33% of the garden's green area, so \
                 pests could take 15% of each harvest there this year, which has 1.11 times the \
                 typical year's degree-days above 10 °C. Starting one of those beds with a family \
                 no other bed grows lowers it. {note}"
            ))
        );
    }

    #[test]
    fn six_families_in_six_beds_keep_the_plan_page_quiet_even_in_a_hot_year() {
        // a sixth of the garden's green area each, under a tenth of a harvest at 1.11 times the
        // typical year's heat
        let garden = first_crops_in_a_hot_year([
            "arugula",
            "basil",
            "tomato",
            "field-pea",
            "spinach",
            "carrot",
        ]);
        assert_eq!(garden.pest_line(), None);
        // the plan Amherst's first season draws sows five families first, since the perennials
        // third in each bed go in only where they're chosen, and two of its beds start with the
        // daisy family
        let amherst = Garden::amherst().expect("Amherst and the shipped tables load");
        assert!(amherst.pest_line().is_some_and(|line| line.contains(
            "Beds 1 and 4 start with endive and stevia, both Asteraceae, 33% of the garden's \
             green area, so pests could take 14% of each harvest there this year, which has 1.04 \
             times the typical year's degree-days above 10 °C"
        )));
    }

    #[test]
    fn a_later_sowing_keeps_the_calendars_lag_to_its_harvest() {
        let library = Library::shipped().expect("tables");
        let crop = library.crop("arugula").expect("arugula").clone();
        let calendar = CropCalendar {
            crop_id: crop.id.clone(),
            plantings: Vec::new(),
            successions: Vec::new(),
            harvest: agv_agro::calendar::HarvestWindow {
                start: 134.0,
                end: 148.0,
                basis: CalendarBasis::DaysToMaturity {
                    backed_off_days: 35.0,
                },
            },
            feasibility: agv_agro::calendar::CalendarFeasibility::Fits { slack_days: 82.0 },
            frost_risk_percentile: agv_agro::types::ExceedancePercentile::P20,
            notes: Vec::new(),
        };
        assert_eq!(
            harvest_days_from(&crop, &calendar, 99.0, 99.0),
            (134.0, 148.0)
        );
        assert_eq!(
            harvest_days_from(&crop, &calendar, 99.0, 120.0),
            (155.0, 169.0)
        );
        // a sowing late enough to push the harvest past new year is no offer here
        assert_eq!(harvest_inside_the_year(&crop, &calendar, 99.0, 340.0), None);
    }
}
