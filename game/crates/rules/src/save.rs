//! Save and continue: the garden as JSON and back. A save holds what the verbs and the seasons
//! changed, and the rest comes back the way `Garden::new` and the season boundary compute it: the
//! place and the catalog from the caller, the season's year and its weather from the seed and the
//! season, the tiles from those years under the row, and the morning's needs from the beds. The
//! row's tile is agv-sim's and has no JSON form, so the save holds the row's west edge and the row
//! is rebuilt from the catalog's example array

use agv_agro::place::Place;
use agv_agro::simulation::typical_year;
use agv_agro::types::{SeasonRecord, SeasonReport};
use serde::{Deserialize, Serialize};

use crate::day::needs_of;
use crate::footprint::Footprint;
use crate::garden::{GameBed, Garden, first_row, season_year};
use crate::library::{GameError, Library};
use crate::light::Tiles;
use crate::plan::Plan;
use crate::weather::SeasonWeather;

/// The save's format. A save another version wrote is refused rather than read by guesswork, so a
/// change to what a save holds raises it. Version 2 holds the seasons a planting stood, which a
/// perennial standing on counts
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
    history: Vec<SeasonRecord>,
    reports: Vec<SeasonReport>,
    plan: Plan,
    accepted: bool,
    between_seasons: bool,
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
            history: self.history.clone(),
            reports: self.reports.clone(),
            plan: self.plan.clone(),
            accepted: self.accepted,
            between_seasons: self.between_seasons,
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
        let save: Save = serde_json::from_str(json).map_err(GameError::Save)?;
        let row = first_row(&save.plot, &library)?.moved_to(save.row_x_m);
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
}
