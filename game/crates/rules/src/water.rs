//! A bed's FAO-56 root-zone balance, one `BalanceDay` a day, as the planner's per-bed balance
//! builds them (`src/recommend/water.ts`, DESIGN.md 4.2).
//!
//! The panels' share of the sun comes off the reference demand through `shade_shortwave_factors`
//! on the bed's monthly shade, the rain is the share the row's footprint leaves the bed, and the
//! crop's basal coefficient and cover follow `stage_calendar_for` and `dual_kc_at`. Each morning
//! the season so far runs through `run_water_balance` with `auto_irrigate: false`. Where the
//! planner runs one crop over a year, the game re-reads the season so far with the root zone of
//! whatever stands in the bed now, and a bed between plantings is fallow ground

use agv_agro::clock::month_of_day;
use agv_agro::types::{Crop, SoilProfile};
use agv_agro::water::{
    BalanceDay, BalanceOptions, BedRain, DailyWeather, Et0Method,
    SITE_REFERENCE_DEPLETION_FRACTION, SITE_REFERENCE_ROOT_DEPTH_M, canopy_cover_from_lai,
    dual_kc_at, effective_root_depth_m, et0_for_day, panel_rain_split, run_water_balance,
    shade_shortwave_factors, soil_water_capacity, stage_calendar_for,
};

use crate::footprint::Footprint;

/// The balance's settings for a bed: its soil, at the root depth and depletion fraction of the crop
/// in it, or of the planner's reference crop where the bed stands empty, at the middle of the
/// texture's available water as the planner's under-panels run takes it
pub fn balance_options(soil: &SoilProfile, crop: Option<&Crop>) -> BalanceOptions {
    let (root_depth_m, depletion_fraction) = crop.map_or(
        (
            SITE_REFERENCE_ROOT_DEPTH_M,
            SITE_REFERENCE_DEPLETION_FRACTION,
        ),
        |crop| {
            (
                crop.roots.max_effective_depth_m,
                crop.roots.depletion_fraction,
            )
        },
    );
    let capacity = soil_water_capacity(
        soil.texture_class,
        effective_root_depth_m(root_depth_m, soil.effective_depth_m),
    );
    BalanceOptions {
        total_available_water_mm: (capacity.total_available_water_mm.lower
            + capacity.total_available_water_mm.upper)
            / 2.0,
        depletion_fraction,
        total_evaporable_mm: capacity.total_evaporable_mm,
        readily_evaporable_mm: capacity.readily_evaporable_mm,
        auto_irrigate: false,
    }
}

/// What the water verb gives a bed, and the drip on a bed: its readily available water, FAO-56
/// equation 83's p times the total available water. It's the depth a root zone at its stress
/// threshold takes to come back to field capacity, the point where the planner's balance refills a
/// bed when it irrigates for itself. The planner's balance holds no depth per method, so drip,
/// sprinkler and hand water alike
pub fn watering_mm(options: &BalanceOptions) -> f64 {
    options.depletion_fraction * options.total_available_water_mm
}

/// A planting's place in the stage calendar: its sowing, and the days from sowing to the end of
/// its harvest, as `bedCropOf` in `src/recommend/water.ts` reads a planting
pub fn season_days(sow_day: f64, harvest_end_day: f64) -> f64 {
    let year = f64::from(agv_agro::clock::DAYS_PER_YEAR);
    let span = (harvest_end_day - sow_day + year) % year;
    if span == 0.0 { year } else { span }
}

/// The crop in a bed on one day, for its basal coefficient and cover
#[derive(Debug, Clone, Copy)]
pub struct Cover<'a> {
    pub crop: &'a Crop,
    pub sow_day: f64,
    pub harvest_end_day: f64,
}

/// What one day's balance reads for a bed
#[derive(Debug, Clone, Copy)]
pub struct Day<'a> {
    pub weather: &'a DailyWeather,
    pub method: Et0Method,
    /// The bed's monthly shade, which takes the panels' share of the sun off the demand
    pub monthly_rsr: &'a [f64; 12],
    pub rain_mm: f64,
    /// The share of the bed under the row's footprint, which the row keeps the rain off
    pub sheltered: f64,
    pub irrigation_mm: f64,
}

/// One day of a bed's balance: the day's reference demand under the bed's shade, its rain past
/// the row and its water, and the crop's coefficient, or fallow ground with no crop in the bed
pub fn balance_day(day: &Day, cover: Option<Cover>) -> BalanceDay {
    let index = day.weather.day_index;
    let month = month_of_day(f64::from(index)) as usize - 1;
    let shortwave = shade_shortwave_factors(day.monthly_rsr)
        .get(month)
        .copied()
        .unwrap_or(1.0);
    let split = panel_rain_split(
        &BedRain {
            bed_id: String::new(),
            sheltered_fraction: day.sheltered,
            drip_multiple: 0.0,
            crossings: Vec::new(),
        },
        false,
    );
    let (kcb, canopy_cover_fraction) = cover.map_or((0.0, 0.0), |cover| {
        let calendar = stage_calendar_for(
            cover.sow_day,
            season_days(cover.sow_day, cover.harvest_end_day),
        );
        let footprint = &cover.crop.footprint;
        let kc = dual_kc_at(
            f64::from(index),
            &calendar,
            canopy_cover_from_lai(footprint.leaf_area_index, footprint.light_extinction_k),
            footprint.height_m.typical_m,
        );
        (kc.basal, kc.canopy_cover_fraction)
    });
    BalanceDay {
        et0_mm: et0_for_day(day.weather, day.method, shortwave),
        rainfall_mm: day.rain_mm * (split.reaching_bed_fraction + split.drip_multiple),
        irrigation_mm: day.irrigation_mm,
        kcb,
        canopy_cover_fraction,
    }
}

/// A day that draws nothing, adds nothing and covers nothing. Run after the season so far, its
/// stress is read from the depletion the season ended on, before any of its own water lands
const PROBE_DAY: BalanceDay = BalanceDay {
    et0_mm: 0.0,
    rainfall_mm: 0.0,
    irrigation_mm: 0.0,
    kcb: 0.0,
    canopy_cover_fraction: 0.0,
};

/// Whether a bed's depletion has gone past its readily available water, where FAO-56's stress
/// coefficient drops below 1.
///
/// `run_water_balance` reports a season's totals and keeps its depletion to itself, so the season
/// so far runs once as it is and once with `PROBE_DAY` after it. The probe day counts as a stress
/// day exactly when the depletion the season ended on is past the readily available water
pub fn needs_water(days: &[BalanceDay], options: &BalanceOptions) -> bool {
    let before = run_water_balance(days, options).stress_days;
    let mut probed = days.to_vec();
    probed.push(PROBE_DAY);
    run_water_balance(&probed, options).stress_days > before
}

/// The share of a bed under the row's footprint, which DESIGN.md 4.2 takes as the panels' share
/// of its rain. The drip strips along the row's edges wait for the rain field's port
pub fn sheltered_share(bed: &Footprint, row: &Footprint) -> f64 {
    bed.share_inside(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agv_agro::types::{SoilDrainage, SoilSource, SoilTexture};

    const LOAM: SoilProfile = SoilProfile {
        ph_units: 6.5,
        texture_class: SoilTexture::Loam,
        drainage: SoilDrainage::Well,
        effective_depth_m: 1.0,
        organic_matter_fraction: 0.03,
        source_id: SoilSource::Default,
        sampled_km: None,
        unreachable: Some(true),
    };

    fn dry_day(et0_mm: f64) -> BalanceDay {
        BalanceDay {
            et0_mm,
            rainfall_mm: 0.0,
            irrigation_mm: 0.0,
            kcb: 1.0,
            canopy_cover_fraction: 1.0,
        }
    }

    #[test]
    fn an_empty_bed_reads_the_reference_root_zone() {
        let options = balance_options(&LOAM, None);
        // loam holds 130 to 190 mm a meter, and the reference roots reach half a meter
        assert!((options.total_available_water_mm - 80.0).abs() < 1e-12);
        assert_eq!(options.depletion_fraction, 0.5);
        assert!(!options.auto_irrigate);
        assert!((watering_mm(&options) - 40.0).abs() < 1e-12);
    }

    #[test]
    fn a_bed_needs_water_once_its_depletion_passes_the_readily_available_water() {
        let options = balance_options(&LOAM, None);
        // 40 mm of readily available water, and a full cover drawing 4 mm of transpiration and
        // 0.048 mm of evaporation a day: nine days end at 36.4 mm, inside it, and the tenth ends
        // at 40.5, past it
        assert!(!needs_water(&[], &options));
        assert!(!needs_water(&vec![dry_day(4.0); 9], &options));
        assert!(needs_water(&vec![dry_day(4.0); 10], &options));
        // a watering of the readily available water on the next day brings it back
        let mut watered = vec![dry_day(4.0); 10];
        watered.push(BalanceDay {
            irrigation_mm: watering_mm(&options),
            ..dry_day(4.0)
        });
        assert!(!needs_water(&watered, &options));
    }

    #[test]
    fn a_season_runs_from_sowing_to_the_end_of_the_harvest() {
        assert_eq!(season_days(100.0, 160.0), 60.0);
        // a harvest past new year wraps
        assert_eq!(season_days(300.0, 40.0), 105.0);
        // a harvest on the sowing day is a whole year, as `bedCropOf` reads it
        assert_eq!(season_days(100.0, 100.0), 365.0);
    }

    #[test]
    fn a_bed_under_the_rows_footprint_loses_that_share_of_its_rain() {
        let bed = Footprint {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            length: 1.0,
        };
        let row = Footprint {
            x: 1.0,
            y: -1.0,
            width: 5.0,
            length: 5.0,
        };
        assert!((sheltered_share(&bed, &row) - 0.5).abs() < 1e-12);
    }
}
