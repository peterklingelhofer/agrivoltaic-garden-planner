//! Which year a season runs on, from `src/simulation/year.ts`: the typical year or one of the
//! measured years the typical year was assembled from, each as the site it made, the weather that
//! made it so and the summary a panel shows (Decision Record 14.1)

use serde::{Deserialize, Serialize};

use crate::clock::season_anchors;
use crate::site::{site_for_year, DEFAULT_FROST_PERCENTILE};
use crate::types::{Site, WeatherYear, YearChoice, YearSummary};

/// A year a season can be run on: the site as it was that year, the weather that made it so, and
/// the summary a panel shows. The typical year is one of these too, so a season never has to know
/// which kind it was handed
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonYear {
    pub site: Site,
    pub weather: WeatherYear,
    pub summary: YearSummary,
}

/// Every choice, in the order the panel offers them
pub const YEAR_CHOICES: [YearChoice; 6] = [
    YearChoice::Typical,
    YearChoice::Driest,
    YearChoice::Wettest,
    YearChoice::Hottest,
    YearChoice::Coolest,
    YearChoice::Random,
];

/// The summary of a year, its frost dates and its heat read at the site's default percentile
fn summarize(site: &Site, weather: &WeatherYear, year: Option<u32>, label: String) -> YearSummary {
    let anchors = season_anchors(site, DEFAULT_FROST_PERCENTILE);
    YearSummary {
        year,
        label,
        rainfall_mm: site.water_limitation.rainfall_mm,
        rain_measured: weather.precip_mm.is_some(),
        reference_et_mm: site.water_limitation.reference_et_mm,
        water_index: site.water_limitation.index,
        water_limited: site.water_limitation.limited,
        gdd_base_10c: site.season_gdd.at(DEFAULT_FROST_PERCENTILE).base_10c,
        frost_free_days: anchors.frost_free_days,
        last_spring_freeze: anchors.last_spring_freeze,
        first_fall_freeze: anchors.first_fall_freeze,
        heat_days_above_30c: site.heat_days_above_30c,
    }
}

/// The typical year, which is no single year, on the site as resolved
pub fn typical_year(site: &Site, weather: &WeatherYear) -> SeasonYear {
    SeasonYear {
        site: site.clone(),
        weather: weather.clone(),
        summary: summarize(site, weather, None, "a typical year".to_owned()),
    }
}

/// The site as it was that year, which is `site_for_year`'s whole job. The TypeScript takes the
/// year and its weather as one `MeasuredYear`
pub fn measured_season_year(site: &Site, year: u32, weather: &WeatherYear) -> SeasonYear {
    let year_site = site_for_year(site, year, weather);
    let summary = summarize(&year_site, weather, Some(year), year.to_string());
    SeasonYear {
        site: year_site,
        weather: weather.clone(),
        summary,
    }
}

/// The year whose `key` is highest, or lowest, keeping the first of equals as the TypeScript's
/// `reduce` keeps the one it holds unless the next is strictly beyond it
fn extreme<K: PartialOrd>(
    years: &[SeasonYear],
    key: impl Fn(&YearSummary) -> K,
    highest: bool,
) -> Option<&SeasonYear> {
    years.iter().fold(None, |best, entry| match best {
        None => Some(entry),
        Some(held) => {
            let better = if highest {
                key(&entry.summary) > key(&held.summary)
            } else {
                key(&entry.summary) < key(&held.summary)
            };
            Some(if better { entry } else { held })
        }
    })
}

/// How hot a year was: its days above 30 C, the figure its card prints, and where two years tie on
/// those the heat of its season. That heat is summed between the year's two frosts, so on its own
/// it reads a warm year with one late frost as a cool one
fn heat_of(summary: &YearSummary) -> (f64, f64) {
    (summary.heat_days_above_30c, summary.gdd_base_10c)
}

/// Which year a choice names.
///
/// The extremes are read off the summaries, so "driest" is the year the beds were thirstiest by
/// the site's own water index, the same year as the one with the least rain at most sites and the
/// more honest measure at all of them, and "hottest" the year with the most days above 30 C.
/// `draw` is a seeded number in [0, 1), so a random year replays. A draw that names no year, below
/// 0 or not a number, falls back to the typical year, as the TypeScript's out-of-range index does
pub fn choose_year<'a>(
    choice: YearChoice,
    typical: &'a SeasonYear,
    years: &'a [SeasonYear],
    draw: f64,
) -> &'a SeasonYear {
    if choice == YearChoice::Typical || years.is_empty() {
        return typical;
    }
    let chosen = match choice {
        YearChoice::Driest => extreme(years, |summary| summary.water_index, true),
        YearChoice::Wettest => extreme(years, |summary| summary.water_index, false),
        YearChoice::Hottest => extreme(years, heat_of, true),
        YearChoice::Coolest => extreme(years, heat_of, false),
        YearChoice::Typical | YearChoice::Random => {
            // `Math.min` keeps a NaN where `f64::min` drops it, so a NaN draw is checked first
            let index = (draw * years.len() as f64).floor();
            if index.is_nan() || index < 0.0 {
                None
            } else {
                years.get(index.min((years.len() - 1) as f64) as usize)
            }
        }
    };
    chosen.unwrap_or(typical)
}

/// `YEAR_CHOICE_LABEL`: the name the panel gives each choice
pub const fn year_choice_label(choice: YearChoice) -> &'static str {
    match choice {
        YearChoice::Typical => "Typical year",
        YearChoice::Driest => "Driest year for the plants",
        YearChoice::Wettest => "Wettest year for the plants",
        YearChoice::Hottest => "Hottest year on record",
        YearChoice::Coolest => "Coolest year on record",
        YearChoice::Random => "Random year from the record",
    }
}
