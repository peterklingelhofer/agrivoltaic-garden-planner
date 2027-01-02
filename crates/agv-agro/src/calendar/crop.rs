//! One crop in one bed, and a whole catalog in one bed, from `src/recommend/calendar.ts`

use super::notes::{
    indoor_raising_days, season_gdd_note, stretched_maturity_note, wet_season_note,
    wet_season_start, wet_season_start_note, with_wet_season, CALENDAR_PROVENANCE_NOTE,
    FALL_HARVEST_NO_ROOM_NOTE, FROST_FREE_NOTE,
};
use super::types::{
    BedCalendar, CalendarBasis, CalendarFeasibility, CropCalendar, HarvestWindow, PlantingMethod,
    PlantingWindow, SeasonShortfall,
};
use super::windows::{
    adequate_light_window, brightest_month, citations_for, frost_citations, frost_hardy,
    harvest_window, month_dli, planting_ceiling, planting_floor, planting_window,
    site_maturity_days, succession_days, DatedBasis, DatedInput,
};
use crate::clock::{
    day_runs, first_day_of_month, forward_days, math_round, maturity_days_from, month_of_day,
    monthly_value_on_day, season_anchors, wrap_day_of_year, DayRun, SeasonAnchors, DAYS_PER_YEAR,
    MIN_SEASON_GDD_PER_DAY,
};
use crate::stages::{
    growing_window_for, light_for_crop, photoperiod_gate, season_gdd_available, season_gdd_gate,
    season_gdd_needed,
};
use crate::types::{BedLight, Crop, DtmReference, ExceedancePercentile, PerennialHarvest, Site};

/// A calendar with no dates: no sowing, no succession, and a harvest that's the first fall freeze
/// alone, with the feasibility that says why
fn barren(
    crop: &Crop,
    anchors: &SeasonAnchors,
    percentile: ExceedancePercentile,
    feasibility: CalendarFeasibility,
    notes: Vec<String>,
) -> CropCalendar {
    CropCalendar {
        crop_id: crop.id.clone(),
        plantings: Vec::new(),
        successions: Vec::new(),
        harvest: HarvestWindow {
            start: anchors.first_fall_freeze,
            end: anchors.first_fall_freeze,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 0.0,
            },
        },
        feasibility,
        frost_risk_percentile: percentile,
        notes,
    }
}

/// The calendar as it is, or one with no dates where the season gate refuses the crop on heat. The
/// two don't count alike, so the calendar can date a crop the gate refuses. The gate carries the
/// need to the base the season's supply is counted on, and the dates come from the need over the
/// crop's own base. Without frost the dates come from the monthly means, and the supply is the
/// weather year's. The days short are the days the carried need takes at the season's own heat, less
/// the season, at least one. A crop with a sow window of its own keeps its dates, since it's in the
/// ground through months that supply leaves out
fn held_to_season_heat(
    calendar: CropCalendar,
    crop: &Crop,
    site: &Site,
    percentile: ExceedancePercentile,
    anchors: &SeasonAnchors,
) -> CropCalendar {
    let Some(thermal) = crop.thermal else {
        return calendar;
    };
    if calendar.plantings.is_empty()
        || crop.sow_window.is_some()
        || season_gdd_gate(crop, site, percentile).passed
    {
        return calendar;
    }
    let supply = season_gdd_available(crop, site, percentile);
    let needed = season_gdd_needed(crop);
    let per_day = (supply / anchors.frost_free_days.max(1.0)).max(MIN_SEASON_GDD_PER_DAY);
    let days = thermal.days_to_maturity.max((needed / per_day).ceil());
    let (first_note, reason) = if anchors.frost_free {
        (FROST_FREE_NOTE, SeasonShortfall::Warmth)
    } else {
        (CALENDAR_PROVENANCE_NOTE, SeasonShortfall::Frost)
    };
    let mut notes = with_wet_season(site, first_note);
    if days > thermal.days_to_maturity {
        notes.push(stretched_maturity_note(thermal.days_to_maturity, days));
    }
    notes.push(season_gdd_note(supply, needed));
    barren(
        crop,
        anchors,
        percentile,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: (days - anchors.frost_free_days).ceil().max(1.0),
            reason,
        },
        notes,
    )
}

/// One crop in one bed. In order: a crop that can't finish never gets a date, a bed that never
/// lights the crop never gets a date, and everything else is anchored to the frost pair at the
/// grower's own risk percentile. A crop the season gate refuses on heat loses the dates it would
/// have got. Where the record holds no frost at that percentile, the dates come from runs of warm,
/// lit days instead
pub fn crop_calendar(
    crop: &Crop,
    site: &Site,
    light: &BedLight,
    percentile: ExceedancePercentile,
) -> CropCalendar {
    let light: &BedLight = &light_for_crop(light, crop);
    let anchors = season_anchors(site, percentile);
    if anchors.frost_free {
        let calendar = frost_free_calendar(crop, site, light, percentile, &anchors);
        return held_to_season_heat(calendar, crop, site, percentile, &anchors);
    }
    let mut notes = with_wet_season(site, CALENDAR_PROVENANCE_NOTE);
    let raising_days = indoor_raising_days(crop.dli_class);
    let reference = site_maturity_days(crop, site, percentile);
    let unlit = |notes: Vec<String>| {
        barren(
            crop,
            &anchors,
            percentile,
            CalendarFeasibility::LightLimited {
                month: brightest_month(crop, site, light),
            },
            notes,
        )
    };

    if let Some(thermal) = crop.thermal {
        if reference > thermal.days_to_maturity {
            notes.push(stretched_maturity_note(thermal.days_to_maturity, reference));
        }
        // a transplant-referenced DTM excludes the raising period, a sow-referenced one includes it
        let counts_from_transplant = thermal.dtm_reference == DtmReference::Transplant;
        let from_sow = reference
            + if counts_from_transplant {
                raising_days
            } else {
                0.0
            };
        let from_transplant = if counts_from_transplant {
            reference
        } else {
            (reference - raising_days).max(1.0)
        };
        let transplantable = raising_days > 0.0;
        let best_case = if transplantable {
            from_sow.min(from_transplant)
        } else {
            from_sow
        };
        let shortfall = (best_case - anchors.frost_free_days).ceil();
        // this shortfall is measured against the frost-free season alone, which is the right
        // season for a crop the calendar dates automatically and the wrong one for a crop sown, by
        // its own catalog window, to spend the frozen months in the ground on purpose, as garlic is
        if shortfall > 0.0 && crop.sow_window.is_none() {
            // the need as the season gate holds it, carried to the base the supply is counted on
            let gdd_supply = season_gdd_available(crop, site, percentile);
            let gdd_needed = season_gdd_needed(crop);
            if gdd_supply < gdd_needed {
                notes.push(season_gdd_note(gdd_supply, gdd_needed));
            }
            return barren(
                crop,
                &anchors,
                percentile,
                CalendarFeasibility::SeasonTooShort {
                    shortfall_days: shortfall,
                    reason: SeasonShortfall::Frost,
                },
                notes,
            );
        }

        let Some(lit) = adequate_light_window(crop, site, light) else {
            return unlit(notes);
        };

        // a crop with its own catalog sow window has already told the calendar when it goes in the
        // ground, so running longer than the frost-free season mustn't read as "raise it indoors
        // instead", an inference for a crop whose dates are otherwise computed automatically.
        // Garlic is 240-plus days sow to harvest because most of them are spent dormant over
        // winter, and that's no sign it needs raising under cover
        let uses_transplant = transplantable
            && (counts_from_transplant
                || (crop.sow_window.is_none() && from_sow > anchors.frost_free_days));
        let dated = |raised: bool| {
            annual_calendar(
                DatedInput {
                    crop,
                    site,
                    percentile,
                    anchors,
                    lit,
                    notes: notes.clone(),
                },
                if raised { from_transplant } else { from_sow },
                if raised { raising_days } else { 0.0 },
                // a crop counted from its sowing is raised only where it can't finish sown outside
                raised && (!counts_from_transplant || from_sow > anchors.frost_free_days),
            )
        };
        let mut calendar = dated(uses_transplant);
        // the count above is against the whole frost-free season, and a crop's room opens on its
        // first planting day, which the soil or the crop's own months can put weeks after the last
        // frost. So a crop that passes the count can still run past the first fall freeze sown
        // outside. An indoor start spends those weeks under cover, and it's the answer where it
        // gives dates
        if transplantable
            && !uses_transplant
            && crop.sow_window.is_none()
            && matches!(
                calendar.feasibility,
                CalendarFeasibility::SeasonTooShort {
                    reason: SeasonShortfall::Frost,
                    ..
                }
            )
        {
            let raised = dated(true);
            if !raised.plantings.is_empty() {
                calendar = raised;
            }
        }
        return held_to_season_heat(calendar, crop, site, percentile, &anchors);
    }

    match adequate_light_window(crop, site, light) {
        None => unlit(notes),
        Some(lit) => perennial_calendar(DatedInput {
            crop,
            site,
            percentile,
            anchors,
            lit,
            notes,
        }),
    }
}

/// An annual's dates, once it's known to finish and the bed lights it: a window from the planting
/// floor to the ceiling, an indoor start ahead of it for a transplant, a second autumn sowing for
/// a frost-hardy crop where a whole first cycle fits in front of it, and the harvest.
///
/// A crop grown to mature into autumn is dated from the autumn end. Its one sowing is the latest
/// that still finishes its harvest by the first fall freeze, the indoor start counts back from
/// that, and no spring sowing is offered (Decision Record 20). Dated from the spring floor,
/// Brussels sprouts would be transplanted on April 3 and harvested in the July heat, where every
/// Extension sheet for the northeast sows them in late May for October. Where that sowing would
/// land before the spring floor, the spring dates stand, with a note.
///
/// A frost-tender short-day crop whose day length puts the first harvest past the first fall
/// freeze is refused by the gate for that reason, and the calendar says the same instead of
/// drawing a harvest the frost takes. The gate does the deciding, and the shortfall is how far past
/// the freeze the harvest from this sowing lands, at least a day (Decision Record 29)
fn annual_calendar(
    mut input: DatedInput<'_>,
    field_days: f64,
    raising_days: f64,
    forced: bool,
) -> CropCalendar {
    let spring = planting_floor(&mut input);
    let ceiling = planting_ceiling(&input, field_days);
    let DatedInput {
        crop,
        site,
        percentile,
        anchors,
        lit,
        mut notes,
    } = input;
    let origin = anchors.origin;
    let hardy = frost_hardy(crop, anchors.threshold_c);
    let fall_sow = wrap_day_of_year(ceiling.day - crop.harvest_duration_days);
    let after_spring = forward_days(origin, fall_sow) - forward_days(origin, spring.day);
    // one cycle has to fit between the spring floor and the autumn end. A second sowing needs a
    // whole first cycle in front of it as well
    let room_for_fall = after_spring >= field_days;
    let fall_first = crop.fall_harvest && hardy && after_spring >= 0.0;
    let fall_basis = CalendarBasis::DaysToMaturity {
        backed_off_days: field_days + crop.harvest_duration_days,
    };
    let floor = if fall_first {
        DatedBasis {
            day: fall_sow,
            basis: fall_basis.clone(),
        }
    } else {
        spring
    };
    if crop.fall_harvest && !fall_first {
        notes.push(FALL_HARVEST_NO_ROOM_NOTE.to_owned());
    }
    let open_days = forward_days(origin, ceiling.day) - forward_days(origin, floor.day);

    if open_days < 0.0 {
        let floor_lit = matches!(floor.basis, CalendarBasis::LightWindow { .. });
        let ceiling_lit = matches!(ceiling.basis, CalendarBasis::LightWindow { .. });
        let feasibility = if floor_lit || ceiling_lit {
            CalendarFeasibility::LightLimited {
                month: if ceiling_lit {
                    lit.last_month
                } else {
                    lit.first_month
                },
            }
        } else {
            CalendarFeasibility::SeasonTooShort {
                shortfall_days: -open_days,
                reason: SeasonShortfall::Frost,
            }
        };
        return barren(crop, &anchors, percentile, feasibility, notes);
    }

    let harvest = harvest_window(
        crop,
        &anchors,
        site.location.latitude_deg,
        floor.day,
        field_days,
    );
    if matches!(harvest.basis, CalendarBasis::DayLength { .. }) && !hardy {
        if let Some(refusal) = photoperiod_gate(crop, site, percentile).limiting {
            let late = forward_days(floor.day, harvest.start)
                - forward_days(floor.day, anchors.first_fall_freeze);
            notes.push(refusal.explanation);
            return barren(
                crop,
                &anchors,
                percentile,
                CalendarFeasibility::SeasonTooShort {
                    shortfall_days: late.max(1.0),
                    reason: SeasonShortfall::DayLength,
                },
                notes,
            );
        }
    }

    let mut plantings = Vec::new();
    let indoor_start = wrap_day_of_year(floor.day - raising_days);
    if raising_days > 0.0 {
        plantings.push(PlantingWindow {
            method: PlantingMethod::StartIndoors,
            earliest: indoor_start,
            recommended: indoor_start,
            latest: wrap_day_of_year(ceiling.day - raising_days),
            // the indoor start is the transplant floor counted back by the raising period, so it
            // inherits whatever set that floor. A frost basis written here would claim frost
            // provenance for dates the frost anchor never set
            basis: floor.basis.clone(),
            citations: citations_for(&floor.basis, crop, site.normals.source),
        });
    }
    let method = if raising_days > 0.0 {
        PlantingMethod::TransplantOut
    } else {
        PlantingMethod::DirectSow
    };
    plantings.push(planting_window(
        crop,
        method,
        &floor,
        ceiling.day,
        site.normals.source,
    ));

    // a second, autumn-maturing sowing, late enough that a full first cycle has finished. For a
    // fall crop the autumn sowing is the first and only one
    if !fall_first && hardy && room_for_fall {
        plantings.push(PlantingWindow {
            method,
            earliest: fall_sow,
            recommended: fall_sow,
            latest: ceiling.day,
            basis: fall_basis,
            citations: frost_citations(site.normals.source),
        });
    }

    CropCalendar {
        crop_id: crop.id.clone(),
        plantings,
        successions: succession_days(crop, floor.day, ceiling.day),
        harvest,
        feasibility: if forced {
            CalendarFeasibility::NeedsIndoorStart {
                // counted from the day it goes out, as the page says it, which a cold spring can
                // put weeks after the last frost
                weeks_before: math_round(raising_days / 7.0),
            }
        } else {
            CalendarFeasibility::Fits {
                slack_days: open_days,
            }
        },
        frost_risk_percentile: percentile,
        notes,
    }
}

/// The catalog's own growing window, from the first day of its end month for the crop's days of
/// picking
fn catalog_window_harvest(crop: &Crop, site: &Site) -> HarvestWindow {
    let window = growing_window_for(crop, site.location.latitude_deg);
    let start = f64::from(first_day_of_month(window.end_month));
    HarvestWindow {
        start,
        end: wrap_day_of_year(start + crop.harvest_duration_days),
        basis: CalendarBasis::CatalogWindow,
    }
}

/// The extension figures count from their region's median last spring freeze, so a harvest is
/// dated off the site's median season whatever frost risk the grower set: that setting moves
/// planting, and a perennial ripens on the season it actually gets
const HARVEST_PERCENTILE: ExceedancePercentile = ExceedancePercentile::P50;

/// A perennial's harvest where the catalog carries an extension harvest calendar for it, placed at
/// the same point in the site's own median season that the source holds in its own (Decision
/// Record 20). A whole-season crop is picked right through the frost-free season. An offset
/// before the source's season counts back from the spring freeze unscaled, since the source picked
/// before its own season opened and no season length applies there yet. One past the source's
/// season counts on from the fall freeze unscaled too, for a crop dug or picked once the ground
/// has started freezing, such as horseradish. One between lands at the same share of the garden's
/// season that it holds of the source's, so a much shorter or longer season moves the harvest with
/// it. A site with no frost in its median year has no freeze to count from there, so it counts
/// from the frost-risk setting's own anchors. A crop with no such figure keeps its catalog window
fn perennial_harvest_window(
    crop: &Crop,
    site: &Site,
    anchors: &SeasonAnchors,
    percentile: ExceedancePercentile,
) -> HarvestWindow {
    let Some(harvest) = &crop.perennial_harvest else {
        return catalog_window_harvest(crop, site);
    };
    let median = season_anchors(site, HARVEST_PERCENTILE);
    let season = if median.frost_free { *anchors } else { median };
    let season_percentile = if median.frost_free {
        percentile
    } else {
        HARVEST_PERCENTILE
    };
    let &PerennialHarvest::AfterLastFreeze {
        after_freeze_days,
        source_season_days,
        ..
    } = harvest
    else {
        return HarvestWindow {
            start: season.last_spring_freeze,
            end: season.first_fall_freeze,
            basis: CalendarBasis::HarvestCalendar {
                after_freeze_days: None,
                source_season_days: None,
                percentile: season_percentile,
                frost_free: None,
            },
        };
    };
    let start = if after_freeze_days < 0.0 {
        wrap_day_of_year(season.last_spring_freeze + after_freeze_days)
    } else if after_freeze_days > source_season_days {
        wrap_day_of_year(season.first_fall_freeze + (after_freeze_days - source_season_days))
    } else {
        wrap_day_of_year(
            season.last_spring_freeze
                + math_round((after_freeze_days * season.frost_free_days) / source_season_days),
        )
    };
    HarvestWindow {
        start,
        end: wrap_day_of_year(start + crop.harvest_duration_days),
        basis: CalendarBasis::HarvestCalendar {
            after_freeze_days: Some(after_freeze_days),
            source_season_days: Some(source_season_days),
            percentile: season_percentile,
            frost_free: None,
        },
    }
}

/// Perennials carry no thermal requirement, so no maturity date can be computed and none is
/// invented. The planting window is the frost-anchored planting season, closing at the first fall
/// freeze. The harvest is the catalog growing window, or an extension harvest calendar's where the
/// catalog carries one
fn perennial_calendar(mut input: DatedInput<'_>) -> CropCalendar {
    let floor = planting_floor(&mut input);
    let DatedInput {
        crop,
        site,
        percentile,
        anchors,
        notes,
        ..
    } = input;
    CropCalendar {
        crop_id: crop.id.clone(),
        plantings: vec![planting_window(
            crop,
            PlantingMethod::TransplantOut,
            &floor,
            anchors.first_fall_freeze,
            site.normals.source,
        )],
        successions: Vec::new(),
        harvest: perennial_harvest_window(crop, site, &anchors, percentile),
        feasibility: CalendarFeasibility::NoThermalData,
        frost_risk_percentile: percentile,
        notes,
    }
}

/// The notes so far, and the wet-season note after them where there is one
fn with_wet(notes: &[String], wet: Option<String>) -> Vec<String> {
    let mut all = notes.to_vec();
    all.extend(wet);
    all
}

/// One crop in one bed where the record holds no frost at this percentile, so no date is measured
/// from a frost. A sowing goes in on any run of days whose soil proxy meets the crop's minimum
/// and, where the archetype carries a heat cutoff, stays below it, and the bed's own light can
/// still close a month. The marker is the start of the longest run, unless that run is the whole
/// year and the site names a wet season: then it moves to the first day of the wettest run of it.
/// Read as a frost on January 1 and another on December 31, the sentinel pair a frost-free record
/// answers with would refuse every annual as too short a season
fn frost_free_calendar(
    crop: &Crop,
    site: &Site,
    light: &BedLight,
    percentile: ExceedancePercentile,
    anchors: &SeasonAnchors,
) -> CropCalendar {
    let means: &[f64] = &site.normals.monthly_mean_temp_c;
    let precip: &[f64] = &site.normals.monthly_precip_mm;
    let mut notes = vec![FROST_FREE_NOTE.to_owned()];
    let short = |notes: &[String], shortfall_days: f64| {
        barren(
            crop,
            anchors,
            percentile,
            CalendarFeasibility::SeasonTooShort {
                shortfall_days: shortfall_days.max(1.0),
                reason: SeasonShortfall::Warmth,
            },
            with_wet(notes, wet_season_note(precip)),
        )
    };
    let unlit = |notes: &[String]| {
        barren(
            crop,
            anchors,
            percentile,
            CalendarFeasibility::LightLimited {
                month: brightest_month(crop, site, light),
            },
            with_wet(notes, wet_season_note(precip)),
        )
    };
    if adequate_light_window(crop, site, light).is_none() {
        return unlit(&notes);
    }

    let thermal = crop.thermal;
    let cutoff = thermal.and_then(|thermal| thermal.gdd_upper_cutoff_c);
    let warm = |day: u32| {
        let value = monthly_value_on_day(means, f64::from(day));
        value >= crop.min_soil_temp_c && cutoff.is_none_or(|cutoff| value < cutoff)
    };
    let minimum = *crop.light.dli_min_mol_m2_day.value();
    let bright = |day: u32| month_dli(light, month_of_day(f64::from(day) - 1.0)) >= minimum;
    // the whole year is what `day_runs` hands back when nothing narrows it, and it's the only run a
    // named wet season may move: a run a heat cutoff or the bed's own light already narrowed keeps
    // the start that narrowing gave it
    let wet_start = wet_season_start(precip);
    let with_start = |runs: Vec<DayRun>| -> Vec<DayRun> {
        let Some(start) = wet_start else {
            return runs;
        };
        runs.into_iter()
            .map(|run| {
                if run.days == DAYS_PER_YEAR {
                    DayRun {
                        start,
                        end: wrap_day_of_year(f64::from(start) - 1.0) as u32,
                        days: DAYS_PER_YEAR,
                    }
                } else {
                    run
                }
            })
            .collect()
    };
    let soil = with_start(day_runs(warm, means));
    let runs = with_start(day_runs(|day| warm(day) && bright(day), means));
    let Some(longest) = runs.first().copied() else {
        return if soil.is_empty() {
            short(
                &notes,
                thermal.map_or(1.0, |thermal| thermal.days_to_maturity),
            )
        } else {
            unlit(&notes)
        };
    };
    // true only for the run `wet_start` actually moved, so a barren result never claims dates it
    // never gave, and a run the light or the heat narrowed never borrows a season it didn't use
    let rain_anchored = |run: &DayRun| wet_start.is_some() && run.days == DAYS_PER_YEAR;
    // a bound is the bed's light only where shade moved it off the start of its soil run
    let basis_of = |run: &DayRun| {
        if soil.iter().any(|candidate| candidate.start == run.start) {
            CalendarBasis::SoilTemperature {
                min_soil_temp_c: crop.min_soil_temp_c,
                frost_free: Some(true),
                rains: rain_anchored(run).then_some(true),
            }
        } else {
            CalendarBasis::LightWindow {
                first_adequate_month: month_of_day(f64::from(run.start) - 1.0),
            }
        }
    };
    let wet_note_for = |run: &DayRun| {
        if rain_anchored(run) {
            wet_season_start_note(precip)
        } else {
            wet_season_note(precip)
        }
    };

    let Some(thermal) = thermal else {
        // a perennial: no maturity date can be computed and none is invented, as on a site with
        // frost. An after-last-freeze figure has no freeze to count from here, so it keeps the
        // catalog window. A whole-season crop is picked over the bed's own longest growing run
        // instead, which `day_runs` already closes the day before its start wherever that run is
        // the whole year
        let harvest = if matches!(
            crop.perennial_harvest,
            Some(PerennialHarvest::WholeSeason { .. })
        ) {
            HarvestWindow {
                start: f64::from(longest.start),
                end: f64::from(longest.end),
                basis: CalendarBasis::HarvestCalendar {
                    after_freeze_days: None,
                    source_season_days: None,
                    percentile,
                    frost_free: Some(true),
                },
            }
        } else {
            catalog_window_harvest(crop, site)
        };
        return CropCalendar {
            crop_id: crop.id.clone(),
            plantings: runs
                .iter()
                .map(|run| {
                    planting_window(
                        crop,
                        PlantingMethod::TransplantOut,
                        &DatedBasis {
                            day: f64::from(run.start),
                            basis: basis_of(run),
                        },
                        f64::from(run.end),
                        site.normals.source,
                    )
                })
                .collect(),
            successions: Vec::new(),
            harvest,
            feasibility: CalendarFeasibility::Fits {
                slack_days: f64::from(longest.days) - 1.0,
            },
            frost_risk_percentile: percentile,
            notes: with_wet(&notes, wet_note_for(&longest)),
        };
    };

    let Some(field_days) = maturity_days_from(&thermal, means, f64::from(longest.start)) else {
        return short(&notes, thermal.days_to_maturity);
    };
    if field_days > thermal.days_to_maturity {
        notes.push(stretched_maturity_note(
            thermal.days_to_maturity,
            field_days,
        ));
    }
    // an annual finishes inside its run. The whole year is a run nothing outgrows
    let fits = |run: &DayRun| run.days >= DAYS_PER_YEAR || f64::from(run.days) > field_days;
    let usable: Vec<DayRun> = runs.iter().copied().filter(|run| fits(run)).collect();
    let Some(first) = usable.first().copied() else {
        // the soil alone would have given a long enough run, so the bed's light is what closed it
        return if soil.iter().any(fits) {
            unlit(&notes)
        } else {
            short(&notes, field_days - f64::from(longest.days))
        };
    };
    let latest_in = |run: &DayRun| {
        if run.days >= DAYS_PER_YEAR {
            f64::from(run.end)
        } else {
            wrap_day_of_year(f64::from(run.end) - field_days)
        }
    };
    let raising_days = if thermal.dtm_reference == DtmReference::Transplant {
        indoor_raising_days(crop.dli_class)
    } else {
        0.0
    };
    let method = if raising_days > 0.0 {
        PlantingMethod::TransplantOut
    } else {
        PlantingMethod::DirectSow
    };
    let plantings = usable
        .iter()
        .flat_map(|run| {
            let floor = DatedBasis {
                day: f64::from(run.start),
                basis: basis_of(run),
            };
            let out = planting_window(crop, method, &floor, latest_in(run), site.normals.source);
            if raising_days == 0.0 {
                return vec![out];
            }
            let indoors = wrap_day_of_year(f64::from(run.start) - raising_days);
            vec![
                PlantingWindow {
                    method: PlantingMethod::StartIndoors,
                    earliest: indoors,
                    recommended: indoors,
                    latest: wrap_day_of_year(latest_in(run) - raising_days),
                    basis: floor.basis.clone(),
                    citations: citations_for(&floor.basis, crop, site.normals.source),
                },
                out,
            ]
        })
        .collect();
    CropCalendar {
        crop_id: crop.id.clone(),
        plantings,
        successions: succession_days(crop, f64::from(first.start), latest_in(&first)),
        harvest: harvest_window(
            crop,
            anchors,
            site.location.latitude_deg,
            f64::from(first.start),
            field_days,
        ),
        feasibility: CalendarFeasibility::Fits {
            slack_days: forward_days(f64::from(first.start), latest_in(&first)),
        },
        frost_risk_percentile: percentile,
        notes: with_wet(&notes, wet_note_for(&first)),
    }
}

/// Every crop of a catalog in one bed, in catalog order
pub fn bed_calendar(
    site: &Site,
    light: &BedLight,
    catalog: &[Crop],
    percentile: ExceedancePercentile,
) -> BedCalendar {
    BedCalendar {
        bed_id: light.bed_id.clone(),
        entries: catalog
            .iter()
            .map(|crop| crop_calendar(crop, site, light, percentile))
            .collect(),
    }
}
