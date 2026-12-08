//! The planner's tables the game reads: the resolved catalog, the companion and rotation rules,
//! the native ranges, the example garden's array and the citation ledger. They're the files
//! `agv-agro`'s own tests read, and the ledger the field guide quotes, compiled in, so a garden
//! never looks for them on disk

use std::fmt;

use agv_agro::place::PlaceError;
use agv_agro::recommend::{NativeRanges, ResolvedNativeRanges};
use agv_agro::types::{Crop, GardenPlot, PvArray, ResolvedCompanions};

use crate::citations::{Source, read_citations};

const CATALOG: &str = include_str!("../../../../data/crops.resolved.json");
const COMPANIONS: &str = include_str!("../../../../data/companions.resolved.json");
const NATIVE_RANGES: &str = include_str!("../../../../data/native-ranges.resolved.json");
/// `scripts/generate-citations-resolved.mjs` writes it from `docs/CITATIONS.csl.json`
const CITATIONS: &str = include_str!("../../../../data/citations.resolved.json");
/// The example garden's plot as `scripts/write-agro-fixtures.mjs` writes it, whose first array is
/// the game's one row
const EXAMPLE_PLOT: &str = include_str!("../../../../crates/agv-agro/tests/fixtures/plot.json");

/// What a garden reads besides its place, loaded once and carried with it
#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    pub crops: Vec<Crop>,
    /// The companion rules, the rotation constraints and the functional groups
    pub companions: ResolvedCompanions,
    pub native_ranges: NativeRanges,
    /// The example garden's first array: collector width, pitch, fixed tilt, clearance, row and
    /// surface azimuths, the module and its transmittance
    pub example_array: PvArray,
    /// The citation ledger, every work in the ledger's order, which the field guide's cards cite
    pub citations: Vec<Source>,
}

impl Library {
    /// The tables as the planner ships them under `data/`, and the example garden's array
    pub fn shipped() -> Result<Library, GameError> {
        let parse_error = |file| move |error| GameError::Data { file, error };
        let mut catalog: serde_json::Value =
            serde_json::from_str(CATALOG).map_err(parse_error("data/crops.resolved.json"))?;
        let crops = serde_json::from_value(catalog["crops"].take())
            .map_err(parse_error("data/crops.resolved.json"))?;
        let companions = serde_json::from_str(COMPANIONS)
            .map_err(parse_error("data/companions.resolved.json"))?;
        let native_ranges = serde_json::from_str::<ResolvedNativeRanges>(NATIVE_RANGES)
            .map_err(parse_error("data/native-ranges.resolved.json"))?
            .ranges;
        let plot: GardenPlot = serde_json::from_str(EXAMPLE_PLOT)
            .map_err(parse_error("crates/agv-agro/tests/fixtures/plot.json"))?;
        let example_array = plot.arrays.into_iter().next().ok_or(GameError::NoArray)?;
        let citations =
            read_citations(CITATIONS).map_err(parse_error("data/citations.resolved.json"))?;
        Ok(Library {
            crops,
            companions,
            native_ranges,
            example_array,
            citations,
        })
    }

    /// The catalog's crop with this id, as `cropById` finds it
    pub fn crop(&self, id: &str) -> Option<&Crop> {
        self.crops.iter().find(|crop| crop.id == id)
    }

    /// The ledger's work with this id
    pub fn source(&self, id: &str) -> Option<&Source> {
        self.citations.iter().find(|source| source.id == id)
    }
}

/// Why a garden couldn't be built
#[derive(Debug)]
pub enum GameError {
    /// The place's files didn't read
    Place(PlaceError),
    /// A shipped table didn't parse
    Data {
        file: &'static str,
        error: serde_json::Error,
    },
    /// The example garden carries no array for the row to copy
    NoArray,
    /// The example garden's array tracks the sun, and the coarse driver takes a fixed tilt
    TrackingArray,
    /// A save didn't read as a garden
    Save(serde_json::Error),
    /// A save another version of the game wrote
    SaveVersion { found: u32, reads: u32 },
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Place(error) => write!(f, "the place didn't load: {error}"),
            Self::Data { file, error } => write!(f, "{file} didn't parse: {error}"),
            Self::NoArray => write!(f, "the example garden has no array for the row"),
            Self::TrackingArray => {
                write!(
                    f,
                    "the example garden's array tracks the sun, and the row needs a fixed tilt"
                )
            }
            Self::Save(error) => write!(f, "the save didn't read as a garden: {error}"),
            Self::SaveVersion { found, reads } => write!(
                f,
                "the save is version {found}, and this game reads version {reads}"
            ),
        }
    }
}

impl std::error::Error for GameError {}

impl From<PlaceError> for GameError {
    fn from(error: PlaceError) -> Self {
        Self::Place(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_tables_read_whole() {
        let library = Library::shipped().expect("the shipped tables parse");
        assert_eq!(library.crops.len(), 264);
        assert!(library.crop("tomato").is_some());
        assert!(library.crop("no-such-crop").is_none());
        assert!(!library.companions.rules.is_empty());
        assert!(!library.companions.rotation.is_empty());
        assert!(library.native_ranges.contains_key("tomato"));
        assert_eq!(library.example_array.id, "array-1");
        let laub = library
            .source("laub2022-shade-meta")
            .expect("in the ledger");
        assert_eq!(laub.tier, Some(crate::citations::Tier::A));
        assert!(!laub.quotes.is_empty());
        assert!(library.source("no-such-work").is_none());
    }
}
