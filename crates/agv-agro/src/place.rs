//! A real place as the game ships it, from the files `scripts/write-place.mjs` writes under
//! `game/assets/places/<slug>/`: the site the planner resolved, its typical year, the measured
//! years the typical one was assembled from, and where each of them came from.
//!
//! Nothing here computes a figure. The site is the planner's own `resolveSite`, each year is the
//! series the app hands the Rust, and the provenance is what `src/data/tmy.ts` and the static
//! layers report. `parse_place` takes the files' text, so the wasm build reads no file.
//! `load_place` reads a place's directory and is the one reader of files in the crate: the game
//! calls it, and the web app never does

use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::types::{LatLon, Site, WeatherSourceId, WeatherYear};

/// A place: its site, its typical year and every measured year behind it
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The directory the place sits in under `game/assets/places/`
    pub slug: String,
    /// The site the planner resolved, on the typical year and the thirty-year normals
    pub site: Site,
    pub typical: WeatherYear,
    /// Each measured year with its calendar year, oldest first, in the order the provenance names
    /// them
    pub years: Vec<(u32, WeatherYear)>,
    pub provenance: Provenance,
}

/// `provenance.json`: which source answered, what each series is, and whom the place credits
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub slug: String,
    pub label: String,
    pub location: LatLon,
    /// The script that wrote the place, from the repository root
    pub script: String,
    /// When the weather was fetched, an ISO 8601 instant in UTC
    pub fetched_utc: String,
    pub weather: WeatherProvenance,
    /// Every upstream the site holds an answer from, with the license and attribution it's used
    /// under. The assumed loam and an empty botanical area credit nobody, so neither is listed
    pub upstreams: Vec<Upstream>,
}

/// The weather's source and the dataset behind each series
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherProvenance {
    pub source: WeatherSourceId,
    pub typical: Dataset,
    /// One per file under `years/`, oldest first
    pub years: Vec<MeasuredDataset>,
}

/// A typical year's label and the year each month was drawn from, January first, as
/// `src/data/tmy.ts` reports them
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dataset {
    pub dataset_label: String,
    pub years_covered: Vec<u32>,
}

/// A measured year's label and the one year it covers, as `src/data/tmy.ts` reports them
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredDataset {
    pub year: u32,
    pub dataset_label: String,
    pub years_covered: Vec<u32>,
}

/// The part of the site lookup an upstream answered
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlacePart {
    /// The typical year, the measured years and the elevation
    Weather,
    /// The thirty years of daily records behind the frost curves and the climate normals
    FrostNormals,
    Soil,
    Hardiness,
    Koppen,
    BotanicalArea,
}

/// One upstream's credit, the license and attribution strings the planner shows for it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upstream {
    pub part: PlacePart,
    pub source_id: String,
    pub license: String,
    pub attribution: String,
}

/// Why a place couldn't be read
#[derive(Debug)]
pub enum PlaceError {
    /// A file of the place couldn't be read off the disk
    Read {
        path: PathBuf,
        error: std::io::Error,
    },
    /// A file didn't parse as what it holds. `file` is its name under the place's directory
    Parse {
        file: String,
        error: serde_json::Error,
    },
    /// The measured years handed in aren't the ones the provenance names, in its order
    Years { given: Vec<u32>, named: Vec<u32> },
}

impl fmt::Display for PlaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, error } => {
                write!(formatter, "can't read {}: {error}", path.display())
            }
            Self::Parse { file, error } => write!(formatter, "{file} doesn't read: {error}"),
            Self::Years { given, named } => write!(
                formatter,
                "the measured years {given:?} aren't the years {named:?} provenance.json names"
            ),
        }
    }
}

impl std::error::Error for PlaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { error, .. } => Some(error),
            Self::Parse { error, .. } => Some(error),
            Self::Years { .. } => None,
        }
    }
}

/// The name a measured year's file has under the place's directory
fn year_file(year: u32) -> String {
    format!("years/{year}.json")
}

fn parse<T: DeserializeOwned>(file: &str, json: &str) -> Result<T, PlaceError> {
    serde_json::from_str(json).map_err(|error| PlaceError::Parse {
        file: file.to_owned(),
        error,
    })
}

/// A place from the text of its files: `site.json`, `typical.json`, each `years/<year>.json` with
/// its calendar year, and `provenance.json`. The years have to be the ones the provenance names,
/// in its order, so a year left out or one from somewhere else is refused rather than read as the
/// record
pub fn parse_place(
    site_json: &str,
    typical_json: &str,
    years: &[(u32, &str)],
    provenance_json: &str,
) -> Result<Place, PlaceError> {
    let provenance: Provenance = parse("provenance.json", provenance_json)?;
    let given: Vec<u32> = years.iter().map(|&(year, _)| year).collect();
    let named: Vec<u32> = provenance
        .weather
        .years
        .iter()
        .map(|entry| entry.year)
        .collect();
    if given != named {
        return Err(PlaceError::Years { given, named });
    }
    Ok(Place {
        slug: provenance.slug.clone(),
        site: parse("site.json", site_json)?,
        typical: parse("typical.json", typical_json)?,
        years: years
            .iter()
            .map(|&(year, json)| Ok((year, parse(&year_file(year), json)?)))
            .collect::<Result<_, PlaceError>>()?,
        provenance,
    })
}

/// A place from its directory, such as `game/assets/places/amherst`. The provenance names the
/// measured years, so the files read are exactly the ones it names
#[cfg(not(target_arch = "wasm32"))]
pub fn load_place(dir: &Path) -> Result<Place, PlaceError> {
    let read = |file: &str| {
        let path = dir.join(file);
        std::fs::read_to_string(&path).map_err(|error| PlaceError::Read { path, error })
    };
    let provenance = read("provenance.json")?;
    let named: Provenance = parse("provenance.json", &provenance)?;
    let texts = named
        .weather
        .years
        .iter()
        .map(|entry| Ok((entry.year, read(&year_file(entry.year))?)))
        .collect::<Result<Vec<_>, PlaceError>>()?;
    let years: Vec<(u32, &str)> = texts
        .iter()
        .map(|(year, text)| (*year, text.as_str()))
        .collect();
    parse_place(
        &read("site.json")?,
        &read("typical.json")?,
        &years,
        &provenance,
    )
}
