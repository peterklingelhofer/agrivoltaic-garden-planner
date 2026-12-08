//! Save and continue: the garden as JSON and back. A save holds what the verbs and the seasons
//! changed, and the rest comes back the way `Garden::new` and the season boundary compute it: the
//! place and the catalog from the caller, the season's year and its weather from the seed and the
//! season, the tiles from those years under the row, and the morning's needs from the beds. The
//! row's tile is agv-sim's and has no JSON form, so the save holds the row's west edge and its
//! module columns, and the row is rebuilt from the catalog's example array

use agv_agro::place::Place;
use agv_agro::simulation::typical_year;
use agv_agro::types::{IrrigationMethod, SeasonRecord, SeasonReport};
use serde::{Deserialize, Serialize};

use crate::barrel::Barrel;
use crate::day::needs_of;
use crate::footprint::Footprint;
use crate::garden::{GameBed, Garden, ROW_MODULE_COLUMNS, irrigation_of, row_of, season_year};
use crate::library::{GameError, Library};
use crate::light::Tiles;
use crate::plan::Plan;
use crate::weather::SeasonWeather;

/// The save's format. A save another version wrote is refused rather than read by guesswork, so a
/// change to what a save holds raises it. Version 2 holds the seasons a planting stood, which a
/// perennial standing on counts. A field added with a default that says what a save without it
/// meant keeps the version: the labor tally, which a save from before it lacks, reads as nothing
/// counted yet, a harvest's weight and the last close's kilograms read as none weighed, and the
/// barrel reads as full. A save from before the barrel has every bed on the planner's default
/// drip, which drew on nothing then, so it reads as every bed watered by hand, as it played
const SAVE_VERSION: u32 = 2;

/// A garden as its save holds it, `version` first
#[derive(Serialize, Deserialize)]
struct Save {
    version: u32,
    seed: u32,
    season: u32,
    day: u32,
    plot: Footprint,
    beds: Vec<GameBed>,
    /// The row's west edge, east of the plot's corner
    row_x_m: f64,
    /// The row's module columns, `ROW_MODULE_COLUMNS` in a save written before the row's length
    /// could change
    #[serde(default = "row_columns_before")]
    row_columns: u32,
    history: Vec<SeasonRecord>,
    reports: Vec<SeasonReport>,
    plan: Plan,
    accepted: bool,
    between_seasons: bool,
    /// This season's minutes so far, 0 in a save written before the tally
    #[serde(default)]
    labor_minutes: f64,
    /// The last close's minutes, `None` in a save written before the tally
    #[serde(default)]
    closed_labor_minutes: Option<f64>,
    /// The last close's kilograms, `None` in a save written before harvests had a weight
    #[serde(default)]
    closed_harvest_kg: Option<f64>,
    /// The last close's grain, seed and dried herb, `None` in a save written before the close
    /// weighed them
    /// apart
    #[serde(default)]
    closed_grain_kg: Option<f64>,
    /// The rain barrel, `None` in a save written before it, which restores with a full one and
    /// every bed watered by hand
    #[serde(default)]
    barrel: Option<Barrel>,
}

/// A save from before the row's length could change holds a row of the columns every row had
fn row_columns_before() -> u32 {
    ROW_MODULE_COLUMNS
}

/// A save's version alone, read first, so a save another version wrote is refused by its number
/// whatever else it holds
#[derive(Deserialize)]
struct Version {
    version: u32,
}

impl Garden {
    /// The garden as JSON: everything but what `Garden::restore` rebuilds
    pub fn save(&self) -> String {
        let save = Save {
            version: SAVE_VERSION,
            seed: self.seed,
            season: self.season,
            day: self.day,
            plot: self.plot,
            beds: self.beds.clone(),
            row_x_m: self.row.footprint.x,
            row_columns: self.row_columns(),
            history: self.history.clone(),
            reports: self.reports.clone(),
            plan: self.plan.clone(),
            accepted: self.accepted,
            between_seasons: self.between_seasons,
            labor_minutes: self.labor_minutes,
            closed_labor_minutes: self.closed_labor_minutes,
            closed_harvest_kg: self.closed_harvest_kg,
            closed_grain_kg: self.closed_grain_kg,
            barrel: Some(self.barrel),
        };
        // a save is numbers, strings, lists and structs of them, which JSON always writes
        serde_json::to_string(&save).expect("a garden writes as JSON")
    }

    /// The garden a save holds, on the place and the catalog it was saved with, which the caller
    /// loads again. A save another version wrote is refused with both version numbers
    pub fn restore(json: &str, place: Place, library: Library) -> Result<Garden, GameError> {
        let Version { version } = serde_json::from_str(json).map_err(GameError::Save)?;
        if version != SAVE_VERSION {
            return Err(GameError::SaveVersion {
                found: version,
                reads: SAVE_VERSION,
            });
        }
        let mut save: Save = serde_json::from_str(json).map_err(GameError::Save)?;
        if save.barrel.is_none() {
            for bed in &mut save.beds {
                bed.irrigation = irrigation_of(IrrigationMethod::Hand);
            }
        }
        let row = row_of(&save.plot, &library, save.row_columns, save.row_x_m)?;
        let typical_tiles = Tiles::of(&typical_year(&place.site, &place.typical), &row.tile);
        let year = season_year(&place, save.seed, save.season);
        let mut garden = Garden {
            weather: SeasonWeather::of(&year),
            season_tiles: Tiles::of(&year, &row.tile),
            year,
            typical_tiles,
            place,
            library,
            seed: save.seed,
            season: save.season,
            day: save.day,
            plot: save.plot,
            beds: save.beds,
            row,
            history: save.history,
            reports: save.reports,
            plan: save.plan,
            accepted: save.accepted,
            between_seasons: save.between_seasons,
            needs: Vec::new(),
            labor_minutes: save.labor_minutes,
            closed_labor_minutes: save.closed_labor_minutes,
            closed_harvest_kg: save.closed_harvest_kg,
            closed_grain_kg: save.closed_grain_kg,
            barrel: save.barrel.unwrap_or_default(),
        };
        garden.needs = needs_of(&garden);
        Ok(garden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_another_version_wrote_is_refused_with_both_numbers() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let json = garden.save();
        assert!(json.starts_with(r#"{"version":2,"#), "{}", &json[..40]);
        let later = json.replacen(r#""version":2"#, r#""version":3"#, 1);
        let refused = Garden::restore(&later, garden.place.clone(), garden.library.clone());
        assert!(matches!(
            refused,
            Err(GameError::SaveVersion { found: 3, reads: 2 })
        ));
        assert_eq!(
            refused.err().map(|error| error.to_string()).as_deref(),
            Some("the save is version 3, and this game reads version 2")
        );
        // the version is read before the rest, so a later save's other changes don't matter, and a
        // save from before perennials stood on is refused by its number too
        let reshaped = r#"{"version":3,"beds":"not beds"}"#;
        assert!(matches!(
            Garden::restore(reshaped, garden.place.clone(), garden.library.clone()),
            Err(GameError::SaveVersion { found: 3, .. })
        ));
        let earlier = json.replacen(r#""version":2"#, r#""version":1"#, 1);
        assert!(matches!(
            Garden::restore(&earlier, garden.place.clone(), garden.library.clone()),
            Err(GameError::SaveVersion { found: 1, reads: 2 })
        ));
        for broken in [
            "",
            "not a garden",
            "{}",
            r#"{"version":2}"#,
            &json[..json.len() / 2],
        ] {
            assert!(
                matches!(
                    Garden::restore(broken, garden.place.clone(), garden.library.clone()),
                    Err(GameError::Save(_))
                ),
                "{broken:.40}"
            );
        }
    }

    #[test]
    fn a_save_from_before_the_labor_tally_restores_with_nothing_counted() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        garden.labor_minutes = 26.0;
        garden.closed_labor_minutes = Some(310.0);
        let json = garden.save();
        let restored = Garden::restore(&json, garden.place.clone(), garden.library.clone())
            .expect("a garden's own save restores");
        assert!(restored == garden);
        // the same version as it was written before the tally, without the tally's two fields
        let mut earlier: serde_json::Value = serde_json::from_str(&json).expect("a save is JSON");
        for field in ["labor_minutes", "closed_labor_minutes"] {
            let removed = earlier.as_object_mut().and_then(|save| save.remove(field));
            assert!(removed.is_some(), "the save holds {field}");
        }
        let restored = Garden::restore(
            &earlier.to_string(),
            garden.place.clone(),
            garden.library.clone(),
        )
        .expect("a version 2 save from before the tally restores");
        assert_eq!(restored.labor_minutes, 0.0);
        assert_eq!(restored.closed_labor_minutes, None);
        garden.labor_minutes = 0.0;
        garden.closed_labor_minutes = None;
        assert!(restored == garden);
    }

    #[test]
    fn a_built_bed_is_kept_and_a_six_bed_save_restores_six() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let six = garden.save();
        crate::apply(&mut garden, crate::Verb::BuildBed);
        assert_eq!(garden.beds.len(), 7);
        let restored =
            Garden::restore(&garden.save(), garden.place.clone(), garden.library.clone())
                .expect("a garden's own save restores");
        assert!(restored == garden);
        let restored = Garden::restore(&six, garden.place.clone(), garden.library.clone())
            .expect("a six-bed save restores");
        assert_eq!(restored.beds.len(), 6);
        assert_eq!(restored.plan.beds.len(), 6);
    }

    #[test]
    fn the_rows_length_is_kept_and_a_save_without_it_restores_at_six_columns() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        crate::apply(&mut garden, crate::Verb::ResizeRow { columns: 4 });
        assert_eq!(garden.row_columns(), 4);
        let json = garden.save();
        let restored = Garden::restore(&json, garden.place.clone(), garden.library.clone())
            .expect("a garden's own save restores");
        assert!(restored == garden);
        // the same version as it was written before the row's length could change, without it
        let mut earlier: serde_json::Value = serde_json::from_str(&json).expect("a save is JSON");
        let removed = earlier
            .as_object_mut()
            .and_then(|save| save.remove("row_columns"));
        assert_eq!(removed, Some(serde_json::json!(4)));
        let restored = Garden::restore(
            &earlier.to_string(),
            garden.place.clone(),
            garden.library.clone(),
        )
        .expect("a version 2 save from before the row's length restores");
        assert_eq!(restored.row_columns(), ROW_MODULE_COLUMNS);
        assert_eq!(restored.row, Garden::amherst().expect("a new garden").row);
    }

    #[test]
    fn a_save_from_before_the_barrel_restores_with_a_full_one_and_beds_watered_by_hand() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        garden.barrel.liters = 120.5;
        crate::apply(&mut garden, crate::Verb::Drip { bed: 2 });
        let json = garden.save();
        let restored = Garden::restore(&json, garden.place.clone(), garden.library.clone())
            .expect("a garden's own save restores");
        assert!(restored == garden);
        assert_eq!(restored.barrel.liters, 120.5);
        assert!(restored.beds[2].drip() && !restored.beds[1].drip());
        // the same version as it was written before the barrel, without it
        let mut earlier: serde_json::Value = serde_json::from_str(&json).expect("a save is JSON");
        let removed = earlier
            .as_object_mut()
            .and_then(|save| save.remove("barrel"));
        assert_eq!(
            removed,
            Some(serde_json::json!({"liters": 120.5, "capacity_l": 1_000.0}))
        );
        // as such a save holds its beds, each on the planner's default drip
        for bed in earlier["beds"].as_array_mut().into_iter().flatten() {
            bed["irrigation"]["method"] = serde_json::json!("drip");
        }
        let restored = Garden::restore(
            &earlier.to_string(),
            garden.place.clone(),
            garden.library.clone(),
        )
        .expect("a version 2 save from before the barrel restores");
        assert_eq!(restored.barrel, Barrel::default());
        assert!(
            restored
                .beds
                .iter()
                .all(|bed| !bed.drip() && bed.irrigated())
        );
        garden.barrel = Barrel::default();
        crate::apply(&mut garden, crate::Verb::Drip { bed: 2 });
        assert!(restored == garden);
    }

    #[test]
    fn a_save_from_before_harvests_had_a_weight_restores_with_none_weighed() {
        let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
        crate::worth::full_sun_for_every_crop(&mut garden, Some((2.0, 4.0)));
        // a harvest picked in bed 3, and a last close that weighed 12.5 kg
        let offer = garden.plan.beds[2].offers[0].clone();
        let day = offer.sow_day as u32;
        let Ok(crate::day::Sowing::Sown(mut planting)) = crate::day::sow(&garden, 2, &offer, day)
        else {
            panic!("the plan's first offer for bed 3 sows");
        };
        planting.ready = true;
        garden.beds[2].plantings.push(planting);
        garden.day = day;
        garden.between_seasons = false;
        crate::apply(&mut garden, crate::Verb::Harvest { bed: 2 });
        assert!(garden.beds[2].plantings[0].kg.is_some());
        garden.closed_harvest_kg = Some(12.5);
        garden.closed_grain_kg = Some(2.5);
        let json = garden.save();
        let restored = Garden::restore(&json, garden.place.clone(), garden.library.clone())
            .expect("a garden's own save restores");
        assert!(restored == garden);
        // the same version as it was written before harvests had a weight, without the last
        // close's kilograms, its grain, seed and dried herb or any planting's weight
        let mut earlier: serde_json::Value = serde_json::from_str(&json).expect("a save is JSON");
        for (field, kg) in [("closed_harvest_kg", 12.5), ("closed_grain_kg", 2.5)] {
            let removed = earlier.as_object_mut().and_then(|save| save.remove(field));
            assert_eq!(removed, Some(serde_json::json!(kg)), "{field}");
        }
        let mut weights = 0;
        for bed in earlier["beds"].as_array_mut().into_iter().flatten() {
            for planting in bed["plantings"].as_array_mut().into_iter().flatten() {
                let removed = planting
                    .as_object_mut()
                    .and_then(|planting| planting.remove("kg"));
                assert!(removed.is_some(), "the save holds each planting's weight");
                weights += 1;
            }
        }
        let plantings: usize = garden.beds.iter().map(|bed| bed.plantings.len()).sum();
        assert_eq!(weights, plantings);
        let restored = Garden::restore(
            &earlier.to_string(),
            garden.place.clone(),
            garden.library.clone(),
        )
        .expect("a version 2 save from before harvests had a weight restores");
        assert_eq!(restored.closed_harvest_kg, None);
        assert_eq!(restored.closed_grain_kg, None);
        assert_eq!(restored.beds[2].plantings[0].kg, None);
        assert_eq!(restored.harvest_kg(), None);
        garden.closed_harvest_kg = None;
        garden.closed_grain_kg = None;
        garden.beds[2].plantings[0].kg = None;
        assert!(restored == garden);
    }
}
