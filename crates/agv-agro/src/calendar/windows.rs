//! The pieces one crop's dates are built from, from `src/recommend/calendar.ts`: the crop's months
//! and the bed's lit run of them, the site's days to maturity, hardiness, successions, citations,
//! the planting floor and ceiling, and the harvest window with a short-day crop's lag

use serde::{Deserialize, Serialize};

use super::notes::SOIL_PROXY_NOTE;
use super::types::{
    CalendarBasis, DatedBy, FrostAnchor, HarvestWindow, PlantingMethod, PlantingWindow,
};
use crate::cited::Cited;
use crate::clock::{
    first_day_at_or_above, first_day_of_month, forward_days, months_in_window, wrap_day_of_year,
    SeasonAnchors, MIN_SEASON_GDD_PER_DAY, MONTH_LENGTH_DAYS, MONTH_START_DAY,
};
use crate::stages::{growing_window_for, season_gdd_available, short_days_from};
use crate::types::{BedLight, Crop, ExceedancePercentile, PerennialHarvest, Site};

/// `at` of `src/data/util.ts`: the value at `index`, or 0 past the end, where the TypeScript reads
/// `undefined ?? 0`
pub(super) fn at(values: &[f64], index: usize) -> f64 {
    values.get(index).copied().unwrap_or(0.0)
}

/// The bed's mean DLI in a month numbered 1 to 12, and 0 for any other number
pub(super) fn month_dli(light: &BedLight, month: u32) -> f64 {
    month.checked_sub(1).map_or(0.0, |index| {
        at(&light.monthly_mean_dli_mol_m2_day, index as usize)
    })
}

/// The crop's months, 1 to 12, through its catalog window at the site's latitude, mirrored south
/// of the equator and wrapping past December. `cropMonths` reads `monthsInWindow` of
/// `src/data/util.ts`, which lists the clock's zero-based months counted from 1 for a window whose
/// ends are 1 to 12, as every catalog window's are
pub fn crop_months(crop: &Crop, site: &Site) -> Vec<u32> {
    months_in_window(growing_window_for(crop, site.location.latitude_deg))
        .into_iter()
        .map(|month| month + 1)
        .collect()
}

/// The first and last month, 1 to 12, of the run of a crop's months a bed lights well enough
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightWindow {
    pub first_month: u32,
    pub last_month: u32,
}

/// The agrivoltaic narrowing: the first unbroken run of months inside the crop's own growing
/// window where this bed's simulated DLI clears the crop's minimum. A bed under panels opens later
/// in spring and closes earlier in autumn. `None` where no month of the window clears it
pub fn adequate_light_window(crop: &Crop, site: &Site, light: &BedLight) -> Option<LightWindow> {
    let minimum = *crop.light.dli_min_mol_m2_day.value();
    let mut first_month = None;
    let mut last_month = 0;
    for month in crop_months(crop, site) {
        if month_dli(light, month) >= minimum {
            first_month.get_or_insert(month);
            last_month = month;
        } else if first_month.is_some() {
            break;
        }
    }
    first_month.map(|first_month| LightWindow {
        first_month,
        last_month,
    })
}

/// The month of the crop's window in which the bed is brightest, the first of them where two tie
pub fn brightest_month(crop: &Crop, site: &Site, light: &BedLight) -> u32 {
    let months = crop_months(crop, site);
    let mut best = months.first().copied().unwrap_or(1);
    let mut brightest = f64::NEG_INFINITY;
    for month in months {
        let dli = month_dli(light, month);
        if dli > brightest {
            brightest = dli;
            best = month;
        }
    }
    best
}

/// Days from the crop's own days-to-maturity reference point to maturity at this site. GDD
/// transfers across latitudes and DTM doesn't, so the slower of the two is taken: a catalog figure
/// measured in a warmer trial region must not promise a harvest the local heat supply can't
/// deliver. 0 for a crop with no thermal requirement
pub fn site_maturity_days(crop: &Crop, site: &Site, frost_free_days: f64) -> f64 {
    let Some(thermal) = crop.thermal else {
        return 0.0;
    };
    let gdd_per_day =
        (season_gdd_available(crop, site) / frost_free_days.max(1.0)).max(MIN_SEASON_GDD_PER_DAY);
    thermal
        .days_to_maturity
        .max((thermal.gdd_to_maturity / gdd_per_day).ceil())
}

/// Hardiness decides whether a harvest may run past the first autumn freeze. Where the catalog
/// carries no cold limit the sign of the frost offset says the same thing: a crop planted before
/// the last frost tolerates one
pub fn frost_hardy(crop: &Crop, threshold_c: f64) -> bool {
    match &crop.cold_hardiness_min_c {
        None => crop.frost_offset_days <= 0.0,
        Some(limit) => *limit.value() <= threshold_c,
    }
}

/// The sowing days from `from` at the crop's succession interval, while the next still lands at
/// or before `to`. Empty for a crop with no interval
pub fn succession_days(crop: &Crop, from: f64, to: f64) -> Vec<f64> {
    let Some(interval) = crop.succession_interval_days else {
        return Vec::new();
    };
    if interval <= 0.0 {
        return Vec::new();
    }
    let span = forward_days(from, to);
    let mut days = Vec::new();
    let mut offset = 0.0;
    while offset <= span {
        days.push(wrap_day_of_year(from + offset));
        offset += interval;
    }
    days
}

/// The work the frost dates rest on, the daily climate normals they're computed from
const FROST_CITATION: &str = "open-meteo";

/// `FROST_CITATIONS` of the TypeScript, as an owned list
pub(super) fn frost_citations() -> Vec<String> {
    vec![FROST_CITATION.to_owned()]
}

/// The citations any provenance of a cited record holds, `cited.citations` in the TypeScript
fn cited_citations<T>(cited: &Cited<T>) -> &[String] {
    match cited {
        Cited::Verbatim { citations, .. }
        | Cited::Derived { citations, .. }
        | Cited::Inferred { citations, .. }
        | Cited::Computed { citations, .. }
        | Cited::Unsourced { citations, .. } => citations,
    }
}

/// The citations of either kind of extension harvest calendar
fn harvest_citations(harvest: &PerennialHarvest) -> &[String] {
    match harvest {
        PerennialHarvest::AfterLastFreeze { citations, .. }
        | PerennialHarvest::WholeSeason { citations } => citations,
    }
}

/// The citation ids behind a basis, in the TypeScript's order. A frost, soil-temperature or
/// days-to-maturity date rests on the climate normals, a light window on the crop's DLI floor, a
/// harvest calendar on its extension source and then the normals, and a day-length date on the
/// works behind the crop's critical length and its days to a harvest. A catalog window cites
/// nothing
pub fn citations_for(basis: &CalendarBasis, crop: &Crop) -> Vec<String> {
    match basis {
        CalendarBasis::FrostOffset { .. }
        | CalendarBasis::SoilTemperature { .. }
        | CalendarBasis::DaysToMaturity { .. } => frost_citations(),
        CalendarBasis::LightWindow { .. } => {
            cited_citations(&crop.light.dli_min_mol_m2_day).to_vec()
        }
        CalendarBasis::HarvestCalendar { .. } => {
            let mut citations = crop
                .perennial_harvest
                .as_ref()
                .map_or_else(Vec::new, |harvest| harvest_citations(harvest).to_vec());
            citations.extend(frost_citations());
            citations
        }
        CalendarBasis::DayLength { .. } => {
            crop.photoperiod.as_ref().map_or_else(Vec::new, |trigger| {
                [
                    trigger.critical_citations.as_slice(),
                    trigger.to_harvest_citations.as_slice(),
                ]
                .concat()
            })
        }
        CalendarBasis::CatalogWindow => Vec::new(),
    }
}

/// The day of year a month numbered 1 to 12 ends on, reading 0 for any other number as `at` does
fn last_day_of_month(month: u32) -> f64 {
    let entry = |table: &[u32; 12]| {
        month
            .checked_sub(1)
            .and_then(|index| table.get(index as usize))
            .copied()
            .unwrap_or(0)
    };
    f64::from(entry(&MONTH_START_DAY) + entry(&MONTH_LENGTH_DAYS))
}

/// A candidate day and what produced it
#[derive(Debug, Clone, PartialEq)]
pub(super) struct DatedBasis {
    pub(super) day: f64,
    pub(super) basis: CalendarBasis,
}

/// What the floor and the ceiling read: the crop, its site and risk, the season's anchors, the
/// bed's lit months, and the notes the calendar is collecting
pub(super) struct DatedInput<'a> {
    pub(super) crop: &'a Crop,
    pub(super) site: &'a Site,
    pub(super) percentile: ExceedancePercentile,
    pub(super) anchors: SeasonAnchors,
    pub(super) lit: LightWindow,
    pub(super) notes: Vec<String>,
}

/// The candidate that comes latest, or earliest, measured forward from the origin. `first` stands
/// where nothing beats it, and of two on one day the one met first stands
fn extreme(origin: f64, first: DatedBasis, rest: Vec<DatedBasis>, later: bool) -> DatedBasis {
    let mut best = first;
    for item in rest {
        let delta = forward_days(origin, item.day) - forward_days(origin, best.day);
        let beats = if later { delta > 0.0 } else { delta < 0.0 };
        if beats {
            best = item;
        }
    }
    best
}

/// A window from the floor's day to `latest`, recommended on the floor's day: with the risk dial
/// already set by the percentile there's no reason to wait
pub(super) fn planting_window(
    crop: &Crop,
    method: PlantingMethod,
    floor: &DatedBasis,
    latest: f64,
) -> PlantingWindow {
    PlantingWindow {
        method,
        earliest: floor.day,
        recommended: floor.day,
        latest,
        basis: floor.basis.clone(),
        citations: citations_for(&floor.basis, crop),
    }
}

/// A month bound is a light bound only where shade moved it. Where the lit run still spans the
/// whole catalog window the constraint is the catalog, and saying otherwise would credit the
/// panels with someone else's decision
fn month_basis(lit: LightWindow, narrowed: bool) -> CalendarBasis {
    if narrowed {
        CalendarBasis::LightWindow {
            first_adequate_month: lit.first_month,
        }
    } else {
        CalendarBasis::CatalogWindow
    }
}

/// The earliest a crop goes in: the latest of three candidates measured forward from the season
/// origin, the frost offset from the last spring freeze, the first day the soil proxy reaches the
/// crop's minimum, and the first day of the bed's lit run. A catalog sow window is the curator's
/// own answer, which no heuristic can outvote, and it's what dates a crop sown in autumn. Garlic
/// goes in the ground in October, and a floor measured forward from the spring freeze would land
/// its sowing in the wrong season or, once the season is long enough to matter, read as an
/// impossible window and refuse the crop outright (the garlic row in `src/data/catalog/rows.ts`).
/// Adds the soil-proxy note where the soil temperature set the floor
pub(super) fn planting_floor(input: &mut DatedInput<'_>) -> DatedBasis {
    let crop = input.crop;
    if let Some(sow_window) = crop.sow_window {
        return DatedBasis {
            day: sow_window.earliest,
            basis: CalendarBasis::CatalogWindow,
        };
    }
    let anchors = input.anchors;
    let lit = input.lit;
    let window = growing_window_for(crop, input.site.location.latitude_deg);
    let mut candidates = vec![DatedBasis {
        day: f64::from(first_day_of_month(lit.first_month)),
        basis: month_basis(lit, lit.first_month != window.start_month),
    }];
    if let Some(soil_day) = first_day_at_or_above(
        &input.site.normals.monthly_mean_temp_c,
        crop.min_soil_temp_c,
        anchors.origin,
    ) {
        candidates.push(DatedBasis {
            day: soil_day,
            basis: CalendarBasis::SoilTemperature {
                min_soil_temp_c: crop.min_soil_temp_c,
                frost_free: None,
                rains: None,
            },
        });
    }
    // a negative offset can reach back past the origin: pea's -14 days off Seville's January 17
    // freeze is day 3, which reads as 352 days forward from a day 16 origin and closes the window.
    // Clamped, the earliest this candidate asks for is the origin, and wherever the offset already
    // lands after it the day is the unclamped one
    let frost_day = wrap_day_of_year(
        anchors.origin
            + (forward_days(anchors.origin, anchors.last_spring_freeze) + crop.frost_offset_days)
                .max(0.0),
    );
    let floor = extreme(
        anchors.origin,
        DatedBasis {
            day: frost_day,
            basis: CalendarBasis::FrostOffset {
                anchor: FrostAnchor::LastSpringFreeze,
                offset_days: crop.frost_offset_days,
                percentile: input.percentile,
            },
        },
        candidates,
        true,
    );
    if matches!(floor.basis, CalendarBasis::SoilTemperature { .. }) {
        input.notes.push(SOIL_PROXY_NOTE.to_owned());
    }
    floor
}

/// The latest a crop goes in: the earlier, measured forward from the season origin, of the first
/// fall freeze counted back by the days in the field and the last day of the bed's lit run. A
/// catalog sow window is authoritative here too. Left to the usual candidates, the days-to-maturity
/// one assumes the whole cycle fits before this cycle's own fall freeze, which is never true of a
/// crop sown in autumn to be harvested the following summer, and it would win the comparison
/// anyway, being the smallest forward distance from a winter origin
pub(super) fn planting_ceiling(input: &DatedInput<'_>, field_days: f64) -> DatedBasis {
    let crop = input.crop;
    if let Some(sow_window) = crop.sow_window {
        return DatedBasis {
            day: sow_window.latest,
            basis: CalendarBasis::CatalogWindow,
        };
    }
    let lit = input.lit;
    let window = growing_window_for(crop, input.site.location.latitude_deg);
    let candidates = vec![DatedBasis {
        day: last_day_of_month(lit.last_month),
        basis: month_basis(lit, lit.last_month != window.end_month),
    }];
    extreme(
        input.anchors.origin,
        DatedBasis {
            // a fall sowing is the first autumn freeze counted back by the days to maturity
            day: wrap_day_of_year(input.anchors.first_fall_freeze - field_days),
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: field_days,
            },
        },
        candidates,
        false,
    )
}

/// A short-day crop's wait from its sowing to its first harvest, and the first day of the run of
/// short days that wait counts from
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortDayLag {
    pub lag_days: f64,
    pub short_from: f64,
}

/// A short-day crop's first harvest comes the later of two days after its sowing: its days to
/// maturity, and its short-day date, the first run of short days that lasts
/// (`stages::short_days_from`) plus its days from there to a harvest. A sowing inside a run that
/// lasts counts from itself. `None` for a crop with no day-length figures, and where no run lasts
/// long enough, which the gate refuses first (Decision Record 29)
pub fn short_day_harvest_lag(
    crop: &Crop,
    latitude_deg: f64,
    sow_day: f64,
    maturity_days: f64,
) -> Option<ShortDayLag> {
    let trigger = crop.photoperiod.as_ref()?;
    let short_from = short_days_from(trigger, latitude_deg, sow_day)?;
    Some(ShortDayLag {
        lag_days: maturity_days.max(forward_days(sow_day, short_from) + trigger.to_harvest_days),
        short_from,
    })
}

/// The harvest from a sowing: the days in the field on, or a short-day crop's wait where that's
/// longer, for the crop's days of picking. A tender crop's picking stops at the first fall freeze
/// wherever the site has one
pub(super) fn harvest_window(
    crop: &Crop,
    anchors: &SeasonAnchors,
    latitude_deg: f64,
    sow_day: f64,
    field_days: f64,
) -> HarvestWindow {
    let lag = short_day_harvest_lag(crop, latitude_deg, sow_day, field_days);
    let start = wrap_day_of_year(sow_day + lag.map_or(field_days, |lag| lag.lag_days));
    let end = wrap_day_of_year(start + crop.harvest_duration_days);
    let cut = !anchors.frost_free
        && !frost_hardy(crop, anchors.threshold_c)
        && forward_days(start, end) > forward_days(start, anchors.first_fall_freeze);
    let basis = match (lag, &crop.photoperiod) {
        (Some(lag), Some(trigger)) => CalendarBasis::DayLength {
            critical_hours: trigger.critical_hours,
            short_from: lag.short_from,
            to_harvest_days: trigger.to_harvest_days,
            maturity_days: field_days,
            latitude_deg,
            dated_by: if lag.lag_days > field_days {
                DatedBy::ShortDays
            } else {
                DatedBy::Maturity
            },
        },
        _ => CalendarBasis::DaysToMaturity {
            backed_off_days: field_days,
        },
    };
    HarvestWindow {
        start,
        end: if cut { anchors.first_fall_freeze } else { end },
        basis,
    }
}
