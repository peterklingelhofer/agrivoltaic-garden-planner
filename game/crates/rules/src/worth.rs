//! What a season's harvest and its row are worth at its close, in human units and no money
//! (DESIGN.md decision 5): the harvest's vegetables and fruit as days of one person's at the World
//! Health Organization's 400 g a day, its grain, pulses, seed and dried herb as their own weight,
//! the row's electricity as days of an average US home's at the Energy Information
//! Administration's yearly figure, and the labor's return in kilograms an hour.
//!
//! A harvest's weight is `day::kilograms`. A crop with no full-sun yield on record brings in its
//! share of full yield and no weight, so a season's kilograms are the weighed harvests' sum, and
//! the close says so where a harvest went unweighed

use agv_agro::laub::LaubCropGroup;
use agv_agro::types::{Crop, OutcomeKind, SeasonReport};

use crate::garden::Garden;
use crate::labor;

/// The least fruit and vegetables a person should eat in a day, in kilograms, by the World
/// Health Organization's "Healthy diet" fact sheet, `who-healthy-diet-fact-sheet` in the ledger:
/// "Everyone older than 10 years of age should aim for at least 400 grams of fruits and
/// vegetables per day"
pub const VEGETABLES_AND_FRUIT_KG_PER_PERSON_DAY: f64 = 0.4;

/// The electricity an average US home bought in 2022, in kWh, by the U.S. Energy Information
/// Administration's "How much electricity does an American home use?",
/// `eia-faq-home-electricity-use` in the ledger: "In 2022, the average annual amount of
/// electricity sold to (purchased by) a U.S. residential electric-utility customer was 10,791
/// kilowatthours (kWh)"
pub const HOME_KWH_PER_YEAR: f64 = 10_791.0;

/// The same home's electricity in a day, the year's figure over the 365 days of 2022
const HOME_KWH_PER_DAY: f64 = HOME_KWH_PER_YEAR / 365.0;

/// Whether a crop's harvest is grain or pulses, which the close weighs apart from the WHO's 400 g
/// of vegetables and fruit: the crops of the Laub groups for small grains and oilseeds, grain
/// legumes, maize and forages. The WHO's sheet names whole grains and pulses as foods of their own
/// beside vegetables and fruits, "Carbohydrates in the diet should come primarily from whole
/// grains, vegetables, fruits and pulses" (`who-healthy-diet-fact-sheet`). The Laub groups are
/// shade-response groups, so a few crops land on the other side of a food's usual line: bush and
/// pole beans and garden peas weigh as pulses, sweet corn as grain, and the tree nuts, coffee and
/// olive as fruit. The sheet the ledger holds, of 26 January 2026, names no starchy root apart, so
/// potatoes and the other tubers and roots count as vegetables
pub fn grain_or_pulse(crop: &Crop) -> bool {
    matches!(
        crop.laub_group,
        LaubCropGroup::C3Cereals
            | LaubCropGroup::GrainLegumes
            | LaubCropGroup::CornC4
            | LaubCropGroup::Forages
    )
}

/// What a crop's full-sun yield on record weighs: the crop as picked for most, and the dried leaf
/// or the seed its sources print for the few `DRY_OR_SEED` names
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The crop as picked
    Fresh,
    /// The leaf, dried
    DryLeaf,
    /// The seed
    Seed,
}

/// The crops whose recorded full-sun yield is dried leaf or seed, in their sources' own words:
/// stevia's "dry green leaves", oregano's and marjoram's "dried leaves", catnip's "dry weight" and
/// caraway's seed. The record, `docs/crop-yields.json`, says the basis in each figure's note, and a
/// `basis` field on the figure is the right home for it later, so the list is the rules' until the
/// record carries one
pub const DRY_OR_SEED: [(&str, Basis); 5] = [
    ("stevia", Basis::DryLeaf),
    ("oregano", Basis::DryLeaf),
    ("marjoram", Basis::DryLeaf),
    ("catnip", Basis::DryLeaf),
    ("caraway", Basis::Seed),
];

/// The basis of a crop's recorded full-sun yield, `Basis::Fresh` for every crop `DRY_OR_SEED`
/// doesn't name
pub fn basis(crop_id: &str) -> Basis {
    DRY_OR_SEED
        .iter()
        .find(|(id, _)| *id == crop_id)
        .map_or(Basis::Fresh, |&(_, basis)| basis)
}

/// Whether the close weighs a crop's harvest apart from the WHO's 400 g of fresh vegetables and
/// fruit, as its own weight with no days: grain and pulses (`grain_or_pulse`), and the dried herbs
/// and seed whose recorded figure isn't a fresh weight (`basis`)
pub fn weighed_apart(crop: &Crop) -> bool {
    grain_or_pulse(crop) || basis(&crop.id) != Basis::Fresh
}

/// What a season's close says its harvest and its row were worth, and what an hour of its labor
/// brought in. A figure the close has nothing to say from is `None`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worth {
    /// The kilograms the season's harvests brought in, each harvest's weight summed. `None` where
    /// no harvest had a weight
    pub harvest_kg: Option<f64>,
    /// The kilograms of `harvest_kg` the close weighs apart from the vegetables and fruit: grain,
    /// pulses, seed and dried herb (`weighed_apart`). `None` where none of them had a weight
    pub grain_kg: Option<f64>,
    /// The kilograms of `harvest_kg` from vegetables and fruit, the rest of it. `None` where every
    /// weighed harvest was weighed apart
    pub produce_kg: Option<f64>,
    /// Every harvest of the season had a weight, so `harvest_kg` is all the beds gave
    pub every_harvest_weighed: bool,
    /// `produce_kg` as days of one person's vegetables and fruit at the WHO's 400 g a day
    pub person_days: Option<f64>,
    /// The row's electricity over the season's year, the report's
    pub energy_kwh: Option<f64>,
    /// `energy_kwh` as days of an average US home's electricity at EIA's figure for 2022
    pub home_days: Option<f64>,
    /// The minutes the season's work took, `labor::closed_minutes`
    pub labor_minutes: Option<f64>,
    /// `harvest_kg` over the hours `labor_minutes` makes, a floor where a harvest had no weight,
    /// since its minutes count and its kilograms don't. `None` without kilograms or minutes
    pub kg_per_hour: Option<f64>,
}

impl Worth {
    /// The figures from a season's own: what its harvests weighed, what of that the close weighs
    /// apart (`weighed_apart`) and whether each harvest had a weight, the row's kWh and the minutes
    /// its work took. The vegetables and fruit are the harvest less what's weighed apart, none
    /// where the two sums are equal: both add the same weights in the same order where every
    /// weighed harvest was weighed apart
    pub fn of(
        harvest_kg: Option<f64>,
        grain_kg: Option<f64>,
        every_harvest_weighed: bool,
        energy_kwh: Option<f64>,
        labor_minutes: Option<f64>,
    ) -> Worth {
        let produce_kg = match (harvest_kg, grain_kg) {
            (Some(kg), Some(grain)) => (kg != grain).then_some(kg - grain),
            (kg, None) => kg,
            (None, Some(_)) => None,
        };
        Worth {
            harvest_kg,
            grain_kg,
            produce_kg,
            every_harvest_weighed,
            person_days: produce_kg.map(|kg| kg / VEGETABLES_AND_FRUIT_KG_PER_PERSON_DAY),
            energy_kwh,
            home_days: energy_kwh.map(|kwh| kwh / HOME_KWH_PER_DAY),
            labor_minutes,
            kg_per_hour: harvest_kg
                .zip(labor_minutes)
                .filter(|&(kg, minutes)| kg > 0.0 && minutes > 0.0)
                .map(|(kg, minutes)| kg / (minutes / 60.0)),
        }
    }

    /// The close of a season's report as the garden kept it: the kilograms and the minutes of its
    /// last close, which an earlier season's report has neither of, and the row's kWh, which every
    /// report holds. The season's boundary and a restored garden's plan page both read it, so the
    /// two say the same
    pub fn closed(garden: &Garden, report: &SeasonReport) -> Worth {
        let last = garden
            .reports
            .last()
            .is_some_and(|last| last.season == report.season);
        // a harvest has a weight just where its crop has a full-sun yield, `day::kilograms`
        let every_harvest_weighed = report
            .outcomes
            .iter()
            .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
            .all(|outcome| {
                garden
                    .library
                    .crop(&outcome.crop_id)
                    .is_some_and(|crop| crop.full_sun_yield.is_some())
            });
        Worth::of(
            garden.closed_harvest_kg.filter(|_| last),
            garden.closed_grain_kg.filter(|_| last),
            every_harvest_weighed,
            report.energy_kwh,
            labor::closed_minutes(garden, report),
        )
    }
}

/// Every crop of the garden's catalog with a full-sun yield of `lower` to `upper` kg/m² a season,
/// a figure of the tests' own, or with none where `range` is `None`, so a test's weights don't
/// hang on what the yield record holds
#[cfg(test)]
pub(crate) fn full_sun_for_every_crop(garden: &mut Garden, range: Option<(f64, f64)>) {
    let figure = range.map(|(lower, upper)| agv_agro::cited::Cited::Derived {
        value: agv_agro::band::interval(lower, upper),
        tier: agv_agro::cited::DataTier::B,
        citations: vec!["a-test-figure".to_owned()],
        derivation: "The tests' own figure".to_owned(),
        caveat: None,
    });
    for crop in &mut garden.library.crops {
        crop.full_sun_yield = figure.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{Sowing, sow};
    use crate::garden::DAYS_PER_SEASON;
    use crate::verbs::{Outcome, Verb, apply};

    #[test]
    fn each_constant_is_the_figure_its_ledger_entry_quotes() {
        let library = crate::Library::shipped().expect("the shipped tables load");
        for (citekey, words) in [
            (
                "who-healthy-diet-fact-sheet",
                "at least 400 grams of fruits and vegetables per day",
            ),
            (
                "eia-faq-home-electricity-use",
                "In 2022, the average annual amount of electricity sold to (purchased by) a U.S. \
                 residential electric-utility customer was 10,791 kilowatthours (kWh)",
            ),
        ] {
            let source = library
                .source(citekey)
                .unwrap_or_else(|| panic!("{citekey} is in data/citations.resolved.json"));
            assert!(
                source.quotes.iter().any(|quote| quote.text.contains(words)),
                "{citekey} quotes {words:?}"
            );
        }
        assert_eq!(VEGETABLES_AND_FRUIT_KG_PER_PERSON_DAY * 1_000.0, 400.0);
        assert_eq!(HOME_KWH_PER_YEAR, 10_791.0);
    }

    #[test]
    fn each_figure_is_its_sources_and_the_return_needs_kilograms_and_minutes() {
        let worth = Worth::of(Some(38.0), None, true, Some(2_100.0), Some(390.0));
        assert_eq!(worth.produce_kg, Some(38.0));
        assert_eq!(worth.person_days, Some(38.0 / 0.4));
        assert_eq!(worth.person_days.map(f64::round), Some(95.0));
        assert_eq!(worth.home_days, Some(2_100.0 / (10_791.0 / 365.0)));
        assert_eq!(worth.home_days.map(f64::round), Some(71.0));
        assert_eq!(worth.kg_per_hour, Some(38.0 / 6.5));
        // no return without both, nor from none of either
        for (kg, minutes) in [
            (None, Some(390.0)),
            (Some(38.0), None),
            (Some(38.0), Some(0.0)),
            (Some(0.0), Some(390.0)),
        ] {
            let worth = Worth::of(kg, None, true, None, minutes);
            assert_eq!(worth.kg_per_hour, None, "{kg:?} kg, {minutes:?} minutes");
            assert_eq!(worth.home_days, None);
        }
        assert_eq!(Worth::of(None, None, true, None, None).person_days, None);
    }

    #[test]
    fn grain_and_pulses_weigh_apart_from_the_vegetables_and_fruit() {
        // 3 kg of the 41 were grain and pulses, so 38 kg are the WHO's vegetables and fruit, and an
        // hour's return is all 41
        let worth = Worth::of(Some(41.0), Some(3.0), true, None, Some(390.0));
        assert_eq!(
            (worth.grain_kg, worth.produce_kg, worth.person_days),
            (Some(3.0), Some(38.0), Some(38.0 / 0.4))
        );
        assert_eq!(worth.kg_per_hour, Some(41.0 / 6.5));
        // a season whose every weighed harvest was grain or pulses has no vegetables and fruit
        let grain = Worth::of(Some(3.0), Some(3.0), true, None, Some(390.0));
        assert_eq!((grain.produce_kg, grain.person_days), (None, None));
        assert_eq!(grain.kg_per_hour, Some(3.0 / 6.5));
        // the Laub groups sort the catalog's crops
        let library = crate::Library::shipped().expect("the shipped tables load");
        let sorted = |id: &str| {
            library
                .crop(id)
                .map(grain_or_pulse)
                .unwrap_or_else(|| panic!("{id} is in the catalog"))
        };
        for id in [
            "wheat-spring",
            "barley",
            "flax",
            "lentil",
            "bean-bush",
            "sweet-corn",
        ] {
            assert!(sorted(id), "{id} weighs as grain or pulses");
        }
        for id in ["tomato", "kale", "strawberry", "apple", "potato", "carrot"] {
            assert!(!sorted(id), "{id} weighs as vegetables and fruit");
        }
        // and the sheet names whole grains and pulses beside vegetables and fruits in its own words
        let source = library
            .source("who-healthy-diet-fact-sheet")
            .expect("who-healthy-diet-fact-sheet is in data/citations.resolved.json");
        assert!(source.quotes.iter().any(|quote| {
            quote.text
                == "Carbohydrates in the diet should come primarily from whole grains, vegetables, \
                    fruits and pulses."
        }));
    }

    #[test]
    fn dried_herbs_and_seed_weigh_apart_from_the_vegetables_and_fruit() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // each listed crop's figure on record says its basis, and each weighs apart
        for (id, listed) in DRY_OR_SEED {
            let crop = garden
                .library
                .crop(id)
                .unwrap_or_else(|| panic!("{id} is in the catalog"));
            let Some(agv_agro::cited::Cited::Derived { derivation, .. }) = &crop.full_sun_yield
            else {
                panic!("{id} has a full-sun yield from the record");
            };
            let words: &[&str] = if listed == Basis::Seed {
                &["seed"]
            } else {
                &["dry", "dried"]
            };
            let derivation = derivation.to_lowercase();
            assert!(
                words.iter().any(|word| derivation.contains(word)),
                "{id}: {derivation}"
            );
            assert_eq!(basis(id), listed);
            assert!(weighed_apart(crop), "{id} weighs apart");
        }
        for id in ["basil", "kale", "tomato", "shiso"] {
            assert_eq!(basis(id), Basis::Fresh);
            let crop = garden.library.crop(id).expect("the crop is in the catalog");
            assert!(!weighed_apart(crop), "{id} weighs as vegetables and fruit");
        }
        // a celery harvest and a stevia one: the stevia's dry leaf weighs apart, with no days
        let offer = garden.plan.beds[2].offers[0].clone();
        let Ok(Sowing::Sown(planting)) = sow(&garden, 2, &offer, offer.sow_day as u32) else {
            panic!("the plan's first offer for bed 3 sows");
        };
        assert_eq!(planting.planting.crop_id, "celery");
        let mut stevia = planting.clone();
        stevia.planting.crop_id = "stevia".to_owned();
        for (bed, mut planting, kg) in [(2, planting, 4.0), (5, stevia, 0.9)] {
            planting.kg = Some(kg);
            garden.beds[bed].plantings.push(planting);
        }
        assert_eq!(garden.harvest_kg(), Some(4.0 + 0.9));
        assert_eq!(garden.grain_kg(), Some(0.9));
        let worth = Worth::of(garden.harvest_kg(), garden.grain_kg(), true, None, None);
        assert_eq!(worth.produce_kg, Some(4.0 + 0.9 - 0.9));
        assert_eq!(worth.person_days, Some((4.0 + 0.9 - 0.9) / 0.4));
    }

    #[test]
    fn a_seasons_close_weighs_its_two_harvests_its_row_and_its_hours() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        full_sun_for_every_crop(&mut garden, Some((2.0, 4.0)));
        // the plan's first crop in each bed of the open column, ripe on the year's last morning
        // and picked by hand
        let beds = [2, 5];
        for bed in beds {
            let offer = garden.plan.beds[bed].offers[0].clone();
            let Ok(Sowing::Sown(mut planting)) = sow(&garden, bed, &offer, offer.sow_day as u32)
            else {
                panic!("the plan's first offer for bed {bed} sows");
            };
            planting.ready = true;
            garden.beds[bed].plantings.push(planting);
        }
        garden.day = DAYS_PER_SEASON;
        garden.between_seasons = false;
        for bed in beds {
            assert!(matches!(
                apply(&mut garden, Verb::Harvest { bed }),
                Outcome::Day(_)
            ));
        }
        let weights: Vec<f64> = beds
            .iter()
            .filter_map(|&bed| garden.beds[bed].plantings[0].kg)
            .collect();
        assert_eq!(weights.len(), 2, "both harvests have a weight");
        let kg = weights[0] + weights[1];
        assert_eq!(garden.harvest_kg(), Some(kg));
        // the plan's first crops in beds 3 and 6 are celery and lentil, a vegetable and a pulse
        let crops = beds.map(|bed| garden.beds[bed].plantings[0].planting.crop_id.clone());
        assert_eq!(crops, ["celery", "lentil"]);
        let grain = weights[1];
        assert_eq!(garden.grain_kg(), Some(grain));
        assert_eq!(garden.labor_minutes, 2.0 * labor::HARVEST_MINUTES);

        let Outcome::Season(boundary) = apply(&mut garden, Verb::EndDay) else {
            panic!("the year's last day closes the season");
        };
        let harvested = boundary
            .report
            .outcomes
            .iter()
            .filter(|outcome| outcome.kind == OutcomeKind::Harvested)
            .count();
        assert_eq!(harvested, 2);
        let worth = boundary.worth;
        let kwh = boundary
            .report
            .energy_kwh
            .expect("the row's year of electricity");
        assert_eq!(
            worth,
            Worth {
                harvest_kg: Some(kg),
                grain_kg: Some(grain),
                produce_kg: Some(kg - grain),
                every_harvest_weighed: true,
                person_days: Some((kg - grain) / 0.4),
                energy_kwh: Some(kwh),
                home_days: Some(kwh / (10_791.0 / 365.0)),
                labor_minutes: Some(30.0),
                kg_per_hour: Some(kg / 0.5),
            }
        );
        // the garden keeps the close's figures for its plan page, and the next season starts
        // from no harvest
        assert_eq!(Worth::closed(&garden, &boundary.report), worth);
        assert_eq!(garden.closed_harvest_kg, Some(kg));
        assert_eq!(garden.closed_grain_kg, Some(grain));
        assert_eq!(garden.harvest_kg(), None);
        // an earlier season's report has the row's figure alone
        let mut earlier = boundary.report.clone();
        earlier.season = 0;
        let row = Worth::closed(&garden, &earlier);
        assert_eq!(
            (row.harvest_kg, row.labor_minutes, row.kg_per_hour),
            (None, None, None)
        );
        assert_eq!(row.home_days, worth.home_days);
    }

    #[test]
    fn a_season_of_crops_with_no_full_sun_yield_closes_with_no_kilograms() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        // with no crop's full-sun yield on record, the season's harvests have no weight
        full_sun_for_every_crop(&mut garden, None);
        let offer = garden.plan.beds[2].offers[0].clone();
        let Ok(Sowing::Sown(mut planting)) = sow(&garden, 2, &offer, offer.sow_day as u32) else {
            panic!("the plan's first offer for bed 3 sows");
        };
        planting.ready = true;
        garden.beds[2].plantings.push(planting);
        garden.day = DAYS_PER_SEASON;
        garden.between_seasons = false;
        apply(&mut garden, Verb::Harvest { bed: 2 });
        let Outcome::Season(boundary) = apply(&mut garden, Verb::EndDay) else {
            panic!("the year's last day closes the season");
        };
        let worth = boundary.worth;
        assert_eq!(
            (worth.harvest_kg, worth.person_days, worth.kg_per_hour),
            (None, None, None)
        );
        assert!(!worth.every_harvest_weighed);
        assert_eq!(worth.labor_minutes, Some(labor::HARVEST_MINUTES));
        assert!(worth.home_days.is_some_and(|days| days > 0.0));
    }
}
