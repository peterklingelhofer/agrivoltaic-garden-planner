//! The calendar's sentences and the wet season they name, from `src/recommend/calendar.ts`: the
//! days a transplant spends indoors, the four fixed notes, the runs of wet months a site names as
//! its rains, and the notes built on them. Every sentence is the TypeScript's word for word, with
//! each number printed as `String(number)` prints it

use super::windows::at;
use crate::clock::{first_day_of_month, math_round, MONTH_NAMES};
use crate::text::js_number;
use crate::types::{DliClass, Site};

/// Days a transplant spends under cover before it goes out, by DLI class: the TypeScript's
/// `INDOOR_RAISING_DAYS` record, as a match so no class can miss its figure. Zero marks a crop
/// that's direct sown only, which is the same statement as "not transplantable", so the two never
/// disagree. A class-level inference from Extension transplant guidance, with no work in the
/// verified corpus
pub const fn indoor_raising_days(class: DliClass) -> f64 {
    match class {
        DliClass::UnderstoryHerbs => 42.0,
        DliClass::LeafyGreens => 28.0,
        DliClass::ForagesC3Pasture => 0.0,
        DliClass::CaneBushBerries => 0.0,
        DliClass::Strawberry => 0.0,
        DliClass::Brassicas => 35.0,
        DliClass::RootTuber => 0.0,
        DliClass::Solanaceae => 42.0,
        DliClass::Cucurbits => 21.0,
        DliClass::Alliums => 56.0,
        DliClass::GrainLegumes => 0.0,
        DliClass::C3Cereals => 0.0,
        DliClass::CornC4 => 0.0,
    }
}

/// The first note of every calendar at a site with frost
pub const CALENDAR_PROVENANCE_NOTE: &str = "Frost dates are computed from the daily climate normals for this place (Open-Meteo, or NASA POWER when Open-Meteo has no answer) at the chosen frost exceedance percentile, the share of years a frost falls outside the dates. The frost offset, the minimum soil temperature and the days-to-maturity figure are curated from land-grant Extension guidance. That guidance isn't in the Sources list, so those three have no citation of their own";

/// The first note of every calendar where the record holds no frost at the chosen percentile
pub const FROST_FREE_NOTE: &str = "The record has no frost at this risk setting, so every date is a soil-temperature date. The monthly mean air temperature for this place (Open-Meteo, or NASA POWER when Open-Meteo has no answer) stands in for soil temperature at seeding depth. The minimum soil temperature and the days-to-maturity figure are curated from land-grant Extension guidance. That guidance isn't in the Sources list, so they have no citation of their own";

/// Added wherever the soil-temperature date set the planting floor
pub const SOIL_PROXY_NOTE: &str = "The soil-temperature date uses the monthly mean air temperature as a proxy for soil temperature at seeding depth, so the date can come too early in a cold, wet spring";

/// Added where a fall-harvest crop keeps its spring dates because no late sowing fits
pub const FALL_HARVEST_NO_ROOM_NOTE: &str = "This crop is usually sown late to mature into autumn, but the season here has no room for a late sowing, so the spring dates stand";

/// The note for a crop whose days to maturity the site's heat supply stretches past the catalog's
pub(super) fn stretched_maturity_note(catalog_days: f64, site_days: f64) -> String {
    format!(
        "The heat supply here stretches maturity from the catalog's {} days to about {}",
        js_number(catalog_days),
        js_number(site_days),
    )
}

/// The note for a crop the season refuses whose degree-days the season also runs short of
pub(super) fn season_gdd_note(supply: f64, needed: f64) -> String {
    format!(
        "The season supplies about {} degree-days (each day's warmth above a base temperature, added up) and this crop needs {}",
        js_number(math_round(supply)),
        js_number(needed),
    )
}

/// The share of the year's rain the months above the mean must hold to be named as the wet season
const WET_SEASON_SHARE: f64 = 0.7;

/// A run of consecutive months, `start` a zero-based month index, wrapping past December
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MonthRun {
    start: usize,
    length: usize,
}

/// `sum` of `src/data/util.ts`, folded from 0 in order as `reduce` folds it, where
/// `Iterator::sum` would start from -0.0
fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0.0, |total, value| total + value)
}

/// `mean` of `src/data/util.ts`, 0 for an empty list
fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        sum(values.iter().copied()) / values.len() as f64
    }
}

/// Runs of consecutive entries in `months`, each a zero-based month index, wrapping past December
/// and sorted by their first month. The walk starts on a month outside every run, so a run across
/// new year is read whole
fn month_runs(months: &[usize]) -> Vec<MonthRun> {
    let wet = |month: usize| months.contains(&month);
    let mut first = 0;
    while wet(first) {
        first += 1;
    }
    let mut runs = Vec::new();
    let mut start = None;
    for step in 1..=12 {
        let month = (first + step) % 12;
        if wet(month) {
            start.get_or_insert(month);
        } else if let Some(run_start) = start.take() {
            let length = (month + 12 - run_start) % 12;
            runs.push(MonthRun {
                start: run_start,
                length: if length == 0 { 12 } else { length },
            });
        }
    }
    runs.sort_by_key(|run| run.start);
    runs
}

/// "June to October", or the one month's name for a run of one
fn run_label(run: MonthRun) -> String {
    let first = MONTH_NAMES.get(run.start).copied().unwrap_or("");
    if run.length == 1 {
        return first.to_owned();
    }
    let last = MONTH_NAMES
        .get((run.start + run.length - 1) % 12)
        .copied()
        .unwrap_or("");
    format!("{first} to {last}")
}

/// Every run's label, joined with "and" in calendar order
fn rain_labels(runs: &[MonthRun]) -> String {
    runs.iter()
        .map(|&run| run_label(run))
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Months above the year's mean rain, wrapped into runs past December, where those months together
/// hold at least `WET_SEASON_SHARE` of the year's rain and number six or fewer. That's what a
/// named wet season is, for the note and for the frost-free calendar's rain-anchored start alike.
/// Empty wherever no season earns the name
fn wet_season_runs(monthly_precip_mm: &[f64]) -> Vec<MonthRun> {
    let total = sum(monthly_precip_mm.iter().copied());
    let threshold = mean(monthly_precip_mm);
    let wet_months: Vec<usize> = monthly_precip_mm
        .iter()
        .enumerate()
        .filter(|&(_, &value)| value > threshold)
        .map(|(month, _)| month)
        .collect();
    if total <= 0.0 || wet_months.is_empty() || wet_months.len() > 6 {
        return Vec::new();
    }
    let wet_total = sum(wet_months.iter().map(|&month| at(monthly_precip_mm, month)));
    if wet_total < WET_SEASON_SHARE * total {
        Vec::new()
    } else {
        month_runs(&wet_months)
    }
}

/// One sentence naming the wet season, where the calendar has no sowing model for it. A place
/// with two rainy seasons gets both named, in calendar order: Nairobi has long rains from March
/// to May and short rains from November to December, and a rule keyed to the single wettest run
/// would never name the second. `None` where no season earns the name
pub fn wet_season_note(monthly_precip_mm: &[f64]) -> Option<String> {
    let runs = wet_season_runs(monthly_precip_mm);
    if runs.is_empty() {
        return None;
    }
    let rains = rain_labels(&runs);
    Some(format!(
        "The rains here fall mostly in {rains}. This calendar doesn't model them, so sow with the rains as local practice says"
    ))
}

/// The provenance note, and the wet-season note after it where the site names one
pub(super) fn with_wet_season(site: &Site, first: &str) -> Vec<String> {
    let mut notes = vec![first.to_owned()];
    notes.extend(wet_season_note(&site.normals.monthly_precip_mm));
    notes
}

/// The rain the run's months hold
fn run_rain_mm(run: MonthRun, monthly_precip_mm: &[f64]) -> f64 {
    sum((0..run.length).map(|step| at(monthly_precip_mm, (run.start + step) % 12)))
}

/// The run holding the most rain, the first of them where two tie. `None` for no runs
fn wettest_run(runs: &[MonthRun], monthly_precip_mm: &[f64]) -> Option<MonthRun> {
    runs.iter().copied().reduce(|best, run| {
        if run_rain_mm(run, monthly_precip_mm) > run_rain_mm(best, monthly_precip_mm) {
            run
        } else {
            best
        }
    })
}

/// The first day of the wet run holding the most rain, where a frost-free site names a wet season:
/// the day its year-round window moves its start to, watered or not. Nairobi's coldest month is
/// July, deep in its cool dry season, so `day_runs` alone would start the window there, while its
/// rains fall mostly from March to May and from November to December. The coolest safe day the
/// soil offers is worth less than the day the rains start, so the window starts on March 1, with
/// the wetter of the two. `None` wherever no season is named, so the coldest-month start stands
pub(super) fn wet_season_start(monthly_precip_mm: &[f64]) -> Option<u32> {
    wettest_run(&wet_season_runs(monthly_precip_mm), monthly_precip_mm)
        .map(|run| first_day_of_month(run.start as u32 + 1))
}

/// Where the rains move a frost-free crop's start, "this calendar doesn't model them" stops being
/// true, and this says the sowing dates start with them instead. Where the site names more than
/// one run it names the wettest, the run the dates follow. It never claims a position of its own,
/// such as "below", since the fold it prints in changes and a place claim wouldn't always land
/// true. `None` wherever no season is named
pub(super) fn wet_season_start_note(monthly_precip_mm: &[f64]) -> Option<String> {
    let runs = wet_season_runs(monthly_precip_mm);
    let wettest = wettest_run(&runs, monthly_precip_mm)?;
    let rains = rain_labels(&runs);
    Some(if runs.len() == 1 {
        format!("The rains here fall mostly in {rains}, and the sowing dates start with them")
    } else {
        format!(
            "The rains here fall mostly in {rains}, and the sowing dates start with the {} rains, the wettest of them",
            run_label(wettest),
        )
    })
}
