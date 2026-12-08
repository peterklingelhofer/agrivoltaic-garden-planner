//! The plan on offer: the planner's own ranking for this place and this light (DESIGN.md 4.1,
//! decision 28), through `agv_agro::recommend::auto_recommend` on the typical year, as the planner
//! recommends.
//!
//! Each bed is offered the first `OFFERS_PER_BED` crops of its ranking that pass, have a sowing
//! window inside the year and a harvest after it, fit the bed at catalog spacing, and that the
//! ground takes. The pipeline reads no rotation history (its `history_for` is empty by design), so
//! the game puts each crop through the ground's rotation on the real history first, the rule a
//! sowing meets in `day::sow`, and offers the next crop of the ranking in place of one the ground
//! refuses. A sowing becomes a `Planting` the way
//! `derivePlanting` in `src/recommend/planting.ts` derives one, a step the Rust port doesn't hold
//! yet. The game simplifies the planner by keeping each planting inside one calendar year, since a
//! season is one measured year and the next season draws its own

use agv_agro::calendar::{
    CalendarBasis, CropCalendar, PlantingMethod, indoor_raising_days, short_day_harvest_lag,
};
use agv_agro::clock::{forward_days, wrap_day_of_year};
use agv_agro::recommend::{AutoRecommendInput, CropPlan, auto_recommend};
use agv_agro::stages::assign_canopy_tier;
use agv_agro::types::{
    BedLight, Crop, Planting, PlantingRole, PvArray, RecommendationVerdict, Spacing,
};

use crate::day::rotation_refusal;
use crate::garden::Garden;
use crate::light::bed_light;

/// How many crops the plan offers each bed, in its ranking's order
pub const OFFERS_PER_BED: usize = 3;

/// The crops on offer for each bed this season
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The season the plan is for
    pub season: u32,
    /// In the order of the garden's beds
    pub beds: Vec<BedPlan>,
}

/// One bed's offers, best first
#[derive(Debug, Clone, PartialEq)]
pub struct BedPlan {
    pub bed_id: String,
    pub offers: Vec<Offer>,
}

/// One crop on offer for a bed, with the dates the planner's calendar gives it
#[derive(Debug, Clone, PartialEq)]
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

/// The plan for the garden's beds under the light the typical year gives them where the row
/// stands now
pub(crate) fn plan_for(garden: &Garden) -> Plan {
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
    let planned = auto_recommend(&AutoRecommendInput {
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
    });
    Plan {
        season: garden.season,
        beds: planned
            .beds
            .iter()
            .zip(&garden.beds)
            .enumerate()
            .map(|(index, (bed_plan, bed))| BedPlan {
                bed_id: bed_plan.bed_id.clone(),
                offers: bed_plan
                    .ranked
                    .iter()
                    .filter_map(|crop_plan| {
                        let crop = library.crop(&crop_plan.recommendation.crop_id)?;
                        let offer = offer_of(crop_plan, crop, bed.footprint.area())?;
                        rotation_refusal(garden, index, crop)
                            .is_none()
                            .then_some(offer)
                    })
                    .take(OFFERS_PER_BED)
                    .collect(),
            })
            .collect(),
    }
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

    #[test]
    fn the_plan_offers_nothing_the_ground_refuses_and_keeps_three_offers() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let offered = |plan: &Plan, bed: usize| -> Vec<String> {
            plan.beds[bed]
                .offers
                .iter()
                .map(|offer| offer.crop_id.clone())
                .collect()
        };
        assert!(offered(&garden.plan, 0).contains(&"arugula".to_owned()));
        // arugula stood in bed 1 last season, and the ground remembers its family
        garden.season = 2;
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
        assert_eq!(offered(&plan, 1), offered(&garden.plan, 1));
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
