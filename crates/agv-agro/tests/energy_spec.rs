//! The energy report driven through the physics, held to what the TypeScript's own tests and the
//! brief ask of it.
//!
//! The first half runs the example garden: the fixture site and the example plot's array
//! (`tests/fixtures/`), a synthetic clear year, the options for each ground cover and the JSON
//! shapes. The second half ports `src/sim/pv/chain.test.ts` and `ground-albedo.test.ts` case for
//! case, on their own site, array and synthetic year, which are built here the way those files
//! build them. Each solar position series is computed once and shared, because a year of the SPA
//! is the slow part of an unoptimized test build

use std::f64::consts::PI;
use std::sync::OnceLock;

use agv_agro::energy::{
    chain_hours, chain_options_for, default_pv_chain_options, energy_ratio, energy_ratio_midpoint,
    no_array_energy_ratio, observer_for, pv_chain_provenance, pv_energy_report, reference_array,
    reference_azimuth_deg, reference_definition_contribution, reference_tilt_deg, resolved_year,
    row_shading_contribution, run_annual_chain_for, REFERENCE_DC_AC_RATIO, REFERENCE_DEFINITION,
    REFERENCE_GROUND_COVER_RATIO, SEA_LEVEL_M,
};
use agv_agro::types::{
    ArrayEnergy, CellTemperatureModel, ClosureComponent, GardenPlot, GroundCover, PvArray,
    PvChainOptions, PvEnergyReport, Site, TrackerConfig, WeatherSourceId, WeatherYear,
};
use agv_agro::water::{et0_method_for, Et0Method, HourlySeries};
use agv_agro::{Cited, IntervalKind, UncertaintySource};
use agv_sim::pv::chain as physics;
use agv_sim::snow::{ground_snow_cover, snow_cover_series};
use agv_sim::units::SOLAR_CONSTANT_W_M2;
use agv_sim::{spa_position, SolarPosition};
use serde_json::{json, Value};

const SITE: &str = include_str!("fixtures/site.json");
const PLOT: &str = include_str!("fixtures/plot.json");

const HOURS: usize = 8760;
/// `Date.UTC(2021, 0, 1)`, where both TypeScript fixtures start their year
const START_2021: f64 = 1_609_459_200_000.0;
const UTC_OFFSET_HOURS: f64 = -5.0;

/// Every number as an `f64`, so a `1` and a `1.0` compare equal
fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(number) => Value::from(
            number
                .as_f64()
                .expect("serde_json reads every number as an f64"),
        ),
        Value::Array(items) => items.iter().map(canonical).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, field)| (key.clone(), canonical(field)))
            .collect(),
        other => other.clone(),
    }
}

/// An object's keys against the TypeScript's, in any order, since a `Value` sorts its keys
fn assert_keys(value: &Value, expected: &[&str]) {
    let mut written: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut expected = expected.to_vec();
    written.sort_unstable();
    expected.sort_unstable();
    assert_eq!(written, expected);
}

fn fixture_site() -> Site {
    serde_json::from_str(SITE).expect("site.json reads as a Site")
}

fn fixture_plot() -> GardenPlot {
    serde_json::from_str(PLOT).expect("plot.json reads as a GardenPlot")
}

/// The synthetic clear-sky year both TypeScript files build, its daylight window aligned to local
/// solar time at UTC-5 so the hours the SPA calls night aren't the hours it calls noon, each value
/// stored in `f32` as its `Float32Array` stores it
fn clear_year(dry_bulb_c: f32) -> WeatherYear {
    let mut ghi_w_m2 = Vec::with_capacity(HOURS);
    let mut dni_w_m2 = Vec::with_capacity(HOURS);
    let mut dhi_w_m2 = Vec::with_capacity(HOURS);
    for i in 0..HOURS {
        let seasonal = 0.6 + 0.4 * ((2.0 * PI * ((i / 24) as f64 - 172.0)) / 365.0).cos();
        let local_hour = ((i % 24) as f64 + UTC_OFFSET_HOURS + 24.0) % 24.0;
        let daylight = ((PI * (local_hour - 6.0)) / 12.0).sin().max(0.0);
        ghi_w_m2.push((950.0 * daylight * seasonal) as f32);
        dni_w_m2.push((800.0 * daylight * seasonal) as f32);
        dhi_w_m2.push((150.0 * daylight * seasonal) as f32);
    }
    WeatherYear {
        source: WeatherSourceId::OpenMeteo,
        utc_offset_hours: UTC_OFFSET_HOURS,
        // the TypeScript fixture's daylight is a function of the hour's own start
        irradiance_offset_ms: 0.0,
        closure_component: Default::default(),
        utc_millis: (0..HOURS)
            .map(|i| START_2021 + i as f64 * 3_600_000.0)
            .collect(),
        ghi_w_m2,
        dni_w_m2,
        dhi_w_m2,
        dry_bulb_c: vec![dry_bulb_c; HOURS],
        dew_point_c: vec![6.0; HOURS],
        wind_speed_m_s: vec![2.0; HOURS],
        pressure_mb: vec![1013.25; HOURS],
        precip_mm: None,
        offset_minutes: vec![-300; HOURS],
    }
}

/// The SPA at each of the weather's instants for the site's observer, as `pv_energy_report`
/// computes it: each hour's irradiance stands at its own moment, and the sun is read there
fn positions_for(site: &Site, weather: &WeatherYear) -> Vec<SolarPosition> {
    let observer = observer_for(site);
    weather
        .irradiance_instants()
        .iter()
        .map(|&millis| spa_position(millis, &observer))
        .collect()
}

/// The brief's synthetic clear year: constant 15 C and 2 m/s
fn mild_year() -> &'static WeatherYear {
    static YEAR: OnceLock<WeatherYear> = OnceLock::new();
    YEAR.get_or_init(|| clear_year(15.0))
}

/// The year the report reads: `mild_year` with its components closed against the sun at the
/// moment each hour stands for (Decision Record 2.5a). The synthetic components don't close, so
/// a figure the report is held to comes from the chain on this year
fn mild_closed() -> &'static WeatherYear {
    static YEAR: OnceLock<WeatherYear> = OnceLock::new();
    YEAR.get_or_init(|| resolved_year(mild_year(), fixture_positions()))
}

fn fixture_positions() -> &'static [SolarPosition] {
    static POSITIONS: OnceLock<Vec<SolarPosition>> = OnceLock::new();
    POSITIONS.get_or_init(|| positions_for(&fixture_site(), mild_year()))
}

/// The example plot's arrays through the brief's clear year, on the garden's own ground
fn example_report() -> &'static PvEnergyReport {
    static REPORT: OnceLock<PvEnergyReport> = OnceLock::new();
    REPORT.get_or_init(|| {
        let site = fixture_site();
        let plot = fixture_plot();
        let options = chain_options_for(&site, mild_year(), plot.ground_cover);
        pv_energy_report(&site, &plot.arrays, mild_year(), &options)
    })
}

/// A computed record's value, citations, model and caveat
fn computed(entry: &Cited<String>) -> (&str, &[String], &str, Option<&str>) {
    match entry {
        Cited::Computed {
            value,
            citations,
            model,
            caveat,
            ..
        } => (value, citations, model, caveat.as_deref()),
        other => panic!("{other:?} isn't a computed record"),
    }
}

#[test]
fn the_reference_array_is_the_same_hardware_in_the_sole_use_layout() {
    let site = fixture_site();
    let array = &fixture_plot().arrays[0];
    let latitude = site.location.latitude_deg;
    let reference = reference_array(array, latitude);

    // 42.37 degrees north clamps to the 35 degree ceiling, facing the equator
    assert_eq!(
        reference.tracker,
        TrackerConfig::Fixed {
            tilt_deg: 35.0,
            surface_azimuth_deg: 180.0,
        }
    );
    assert_eq!(reference.geometry.pitch_m, 3.524 / 0.4);
    let ratio = reference.geometry.collector_width_m / reference.geometry.pitch_m;
    assert!(
        (ratio - REFERENCE_GROUND_COVER_RATIO).abs() < 1e-15,
        "{ratio}"
    );
    // everything else is the array's own, the derived metrics included, which the chain never reads
    let mut back = reference.clone();
    back.tracker = array.tracker;
    back.geometry.pitch_m = array.geometry.pitch_m;
    assert_eq!(&back, array);

    for (latitude, tilt, azimuth) in [
        (5.0, 10.0, 180.0),
        (20.0, 20.0, 180.0),
        (0.0, 10.0, 180.0),
        (-33.9, 33.9, 0.0),
        (-50.0, 35.0, 0.0),
    ] {
        assert_eq!(reference_tilt_deg(latitude), tilt, "tilt at {latitude}");
        assert_eq!(
            reference_azimuth_deg(latitude),
            azimuth,
            "azimuth at {latitude}"
        );
    }
}

#[test]
fn the_options_for_a_garden_carry_its_ground_and_its_winter() {
    let site = fixture_site();
    let normals = &site.normals;
    let january = ground_snow_cover(
        &normals.monthly_mean_temp_c,
        &normals.monthly_precip_mm,
        15.0,
    );
    let july = ground_snow_cover(
        &normals.monthly_mean_temp_c,
        &normals.monthly_precip_mm,
        196.0,
    );
    // the fixture's January is -2 C and wet, and its July is 24 C
    assert!(january > 0.5, "January reads {january}");
    assert_eq!(july, 0.0);

    for cover in GroundCover::ALL {
        let options = chain_options_for(&site, mild_year(), cover);
        assert_eq!(options.ground_albedo, cover.albedo(), "{cover:?}");
        let snow = options.snow_cover.as_deref().expect("a snow series");
        assert_eq!(snow.len(), HOURS);
        for (hour, value) in snow.iter().enumerate().take(24 * 15).skip(24 * 14) {
            assert_eq!(*value, january as f32, "{cover:?} at hour {hour}");
        }
        assert_eq!(snow[24 * 195], july as f32, "{cover:?}");
        // and the rest is the defaults
        assert_eq!(
            PvChainOptions {
                ground_albedo: options.ground_albedo,
                snow_cover: None,
                ..default_pv_chain_options()
            },
            PvChainOptions {
                snow_cover: None,
                ..options.clone()
            }
        );
    }
}

#[test]
fn a_clear_year_reports_finite_positive_energy_for_the_example_plot() {
    let report = example_report();
    let positive = [
        ("nameplateDcKw", report.nameplate_dc_kw),
        ("nameplateAcKw", report.nameplate_ac_kw),
        ("dcAcRatio", report.dc_ac_ratio),
        ("annualAcKwh", report.annual_ac_kwh),
        ("systemLossFraction", report.system_loss_fraction),
        ("specificYieldKwhPerKwp", report.specific_yield_kwh_per_kwp),
        ("annualAcKwhPerM2Land", report.annual_ac_kwh_per_m2_land),
        ("landAreaM2", report.land_area_m2),
        (
            "reference.annualAcKwhPerM2Land",
            report.reference.annual_ac_kwh_per_m2_land,
        ),
    ];
    for (name, value) in positive {
        assert!(value.is_finite() && value > 0.0, "{name} is {value}");
    }
    for value in [report.clipping_loss_kwh, report.clipping_loss_fraction] {
        assert!(value.is_finite() && value >= 0.0, "clipping reads {value}");
    }

    assert_eq!(report.arrays.len(), 1);
    for array in &report.arrays {
        assert_eq!(array.array_id, "array-1");
        // 3 rows of 14, two modules up each 3.524 m collector
        assert_eq!(array.module_count, 84);
        for (name, value) in [
            ("apertureAreaM2", array.aperture_area_m2),
            ("landAreaM2", array.land_area_m2),
            ("groundCoverRatio", array.ground_cover_ratio),
            ("annualPoaKwhPerM2", array.annual_poa_kwh_per_m2),
            ("bifacialGainFraction", array.bifacial_gain_fraction),
            ("annualDcKwh", array.annual_dc_kwh),
            ("annualAcKwh", array.annual_ac_kwh),
            ("specificYieldKwhPerKwp", array.specific_yield_kwh_per_kwp),
            ("performanceRatio", array.performance_ratio),
        ] {
            assert!(value.is_finite() && value > 0.0, "{name} is {value}");
        }
        assert!(array.annual_ac_kwh <= array.annual_dc_kwh);
    }
    let land: f64 = report.arrays.iter().map(|array| array.land_area_m2).sum();
    assert_eq!(report.land_area_m2, land);
    assert_eq!(
        report.annual_ac_kwh_per_m2_land,
        report.annual_ac_kwh / report.land_area_m2
    );

    for (name, fraction) in [
        ("systemLossFraction", report.system_loss_fraction),
        ("rowShadingLossFraction", report.row_shading_loss_fraction),
        ("bifacialGainFraction", report.bifacial_gain_fraction),
        ("clippingLossFraction", report.clipping_loss_fraction),
    ] {
        assert!((0.0..=1.0).contains(&fraction), "{name} is {fraction}");
    }
    assert_eq!(report.provenance.len(), 10);
    assert_eq!(report.provenance, pv_chain_provenance());
}

/// The ratio's midpoint under Faiman and its spread against Sandia, measured here by hand: each
/// array at the options' DC:AC ratio over its sole-use reference at the reference's, through
/// each model, for options that name Faiman
fn measured_ratio(
    arrays: &[PvArray],
    options: &PvChainOptions,
    latitude: f64,
    weather: &WeatherYear,
    positions: &[SolarPosition],
) -> (f64, f64) {
    let run = |model: CellTemperatureModel, sole_use: bool| -> Vec<ArrayEnergy> {
        let options = PvChainOptions {
            cell_temperature_model: model,
            dc_ac_ratio: if sole_use {
                REFERENCE_DC_AC_RATIO
            } else {
                options.dc_ac_ratio
            },
            ..options.clone()
        };
        arrays
            .iter()
            .map(|array| {
                let array = if sole_use {
                    reference_array(array, latitude)
                } else {
                    array.clone()
                };
                run_annual_chain_for(&array, weather, positions, &options, latitude)
            })
            .collect()
    };
    let faiman = energy_ratio_midpoint(
        &run(CellTemperatureModel::Faiman, false),
        &run(CellTemperatureModel::Faiman, true),
    );
    let sandia = energy_ratio_midpoint(
        &run(CellTemperatureModel::Sapm, false),
        &run(CellTemperatureModel::Sapm, true),
    );
    (faiman, (sandia - faiman).abs() / (2.0 * faiman))
}

/// The band's three terms in their order, the third measured here independently by running the
/// arrays and their references through the Sandia model
#[test]
fn the_energy_ratio_measures_the_spread_between_faiman_and_sandia() {
    let site = fixture_site();
    let plot = fixture_plot();
    let report = example_report();
    let options = chain_options_for(&site, mild_year(), plot.ground_cover);
    let latitude = site.location.latitude_deg;
    let positions = fixture_positions();

    let contributions = &report.energy_ratio.contributions;
    assert_eq!(contributions.len(), 3);
    assert_eq!(contributions[0], reference_definition_contribution());
    assert_eq!(contributions[1], row_shading_contribution(&plot.arrays));

    let (faiman, spread) =
        measured_ratio(&plot.arrays, &options, latitude, mild_closed(), positions);
    assert!(spread > 0.0 && spread < 0.01, "a spread of {spread}");
    assert_eq!(contributions[2].source, UncertaintySource::OpticalGeometry);
    assert_eq!(contributions[2].half_width_fraction, spread);
    assert_eq!(
        contributions[2].note,
        format!(
            "Measured spread between the Faiman and Sandia cell-temperature models, {:.2} percent of the ratio. It's small because both systems are run through the same model",
            spread * 200.0
        )
    );

    // the midpoint is the plot's energy per land area over the reference's, widened by each term
    let midpoint = report.annual_ac_kwh_per_m2_land / report.reference.annual_ac_kwh_per_m2_land;
    assert_eq!(midpoint, faiman);
    let (lower, upper) = contributions
        .iter()
        .fold((midpoint, midpoint), |(lower, upper), term| {
            (
                lower * (1.0 - term.half_width_fraction),
                upper * (1.0 + term.half_width_fraction),
            )
        });
    assert_eq!(report.energy_ratio.interval.lower, lower);
    assert_eq!(report.energy_ratio.interval.upper, upper);
    assert_eq!(report.energy_ratio.confidence, 0.8);
    assert_eq!(report.energy_ratio.interval_kind, IntervalKind::Range);
    assert_eq!(
        report.energy_ratio.dominant_source,
        UncertaintySource::OpticalGeometry
    );
}

/// One dual-axis array anywhere in the plot adds the bypass-diode sentence, and the band stays
#[test]
fn the_row_shading_note_adds_a_sentence_for_a_dual_axis_array_only() {
    let plot = fixture_plot();
    let fixed = row_shading_contribution(&plot.arrays);
    let mut dual = plot.arrays[0].clone();
    dual.tracker = TrackerConfig::DualAxis {
        max_rotation_deg: 60.0,
        min_elevation_deg: 5.0,
    };
    let mut both = plot.arrays.clone();
    both.push(dual.clone());
    for arrays in [vec![dual], both] {
        let longer = row_shading_contribution(&arrays);
        assert_eq!(
            longer.note,
            format!("{}. For a dual-axis array the bypass-diode rule moves the year by far more than this band, which carries the rows' error only", fixed.note)
        );
        assert_eq!(longer.half_width_fraction, fixed.half_width_fraction);
        assert_eq!(longer.source, fixed.source);
    }
    assert!(!fixed.note.contains("bypass-diode rule moves"));
}

/// Two arrays, the example's and a tracker beside it, sum their energy and weight their fractions
/// by DC nameplate
#[test]
fn a_plot_of_two_arrays_sums_them_and_weights_by_nameplate() {
    let site = fixture_site();
    let plot = fixture_plot();
    let mut tracker = plot.arrays[0].clone();
    tracker.id = "array-2".to_owned();
    tracker.geometry.modules_per_row = 10;
    tracker.geometry.origin_m.y_m = 40.0;
    tracker.tracker = TrackerConfig::SingleAxisHorizontalNs {
        axis_tilt_deg: 0.0,
        axis_azimuth_deg: 180.0,
        max_rotation_deg: 55.0,
        backtracking: true,
        panels_above_axis_m: None,
    };
    let arrays = vec![plot.arrays[0].clone(), tracker];
    let options = chain_options_for(&site, mild_year(), plot.ground_cover);
    let report = pv_energy_report(&site, &arrays, mild_year(), &options);

    let [first, second] = report.arrays.as_slice() else {
        panic!("two arrays in, {} out", report.arrays.len());
    };
    assert_eq!(first.array_id, "array-1");
    assert_eq!(second.array_id, "array-2");
    assert_eq!(first, &example_report().arrays[0]);
    assert_eq!(
        report.nameplate_dc_kw,
        first.nameplate_dc_kw + second.nameplate_dc_kw
    );
    assert_eq!(
        report.nameplate_ac_kw,
        first.nameplate_ac_kw + second.nameplate_ac_kw
    );
    assert_eq!(
        report.annual_ac_kwh,
        first.annual_ac_kwh + second.annual_ac_kwh
    );
    assert_eq!(
        report.land_area_m2,
        first.land_area_m2 + second.land_area_m2
    );
    let weight = |pick: fn(&ArrayEnergy) -> f64| {
        (pick(first) * first.nameplate_dc_kw + pick(second) * second.nameplate_dc_kw)
            / (first.nameplate_dc_kw + second.nameplate_dc_kw)
    };
    assert_eq!(
        report.row_shading_loss_fraction,
        weight(|entry| entry.row_shading_loss_fraction)
    );
    assert_eq!(
        report.bifacial_gain_fraction,
        weight(|entry| entry.bifacial_gain_fraction)
    );
    assert_ne!(
        first.row_shading_loss_fraction,
        second.row_shading_loss_fraction
    );
}

#[test]
fn a_plot_with_no_arrays_reports_zeros_and_the_no_array_band() {
    let site = fixture_site();
    let report = pv_energy_report(&site, &[], mild_year(), &default_pv_chain_options());
    assert!(report.arrays.is_empty());
    for value in [
        report.nameplate_dc_kw,
        report.dc_ac_ratio,
        report.annual_ac_kwh,
        report.clipping_loss_fraction,
        report.system_loss_fraction,
        report.specific_yield_kwh_per_kwp,
        report.annual_ac_kwh_per_m2_land,
        report.land_area_m2,
        report.reference.annual_ac_kwh_per_m2_land,
    ] {
        // positive zero, which JSON writes as the TypeScript's 0
        assert_eq!(value.to_bits(), 0, "{value}");
    }
    let none = no_array_energy_ratio();
    assert_eq!(report.energy_ratio.interval, none.interval);
    assert_eq!(none.interval.lower.to_bits(), 0);
    assert_eq!(none.interval.upper.to_bits(), 0);
    assert!(none.contributions.is_empty());
    assert_eq!(none.confidence, 0.8);
    assert_eq!(none.interval_kind, IntervalKind::Range);
    assert_eq!(none.dominant_source, UncertaintySource::OpticalGeometry);
}

/// A year whose irradiance stands half an hour into each hour, as NSRDB's does, has its sun read at
/// :30 (Decision Record 2.5a). Its report equals the report of the same hours with their instants
/// written into `utc_millis` and no offset left, and differs from the report of the year read at
/// its starts
#[test]
fn the_report_reads_each_hours_sun_at_the_moment_its_irradiance_stands_for() {
    let site = fixture_site();
    let plot = fixture_plot();
    let options = chain_options_for(&site, mild_year(), plot.ground_cover);
    let mut offset = mild_year().clone();
    offset.irradiance_offset_ms = 1_800_000.0;
    let mut moved = mild_year().clone();
    moved.utc_millis = offset.irradiance_instants();
    assert_eq!(moved.utc_millis[0], START_2021 + 1_800_000.0);

    let by_offset = pv_energy_report(&site, &plot.arrays, &offset, &options);
    let by_instants = pv_energy_report(&site, &plot.arrays, &moved, &options);
    assert_eq!(by_offset, by_instants);
    // and each hour of its chain carries the instant its sun was read at
    let hours = chain_hours(&offset, &positions_for(&site, &offset));
    assert_eq!(hours[17].sample.utc_millis, moved.utc_millis[17]);
    assert_ne!(
        by_offset.annual_ac_kwh,
        pv_energy_report(&site, &plot.arrays, mild_year(), &options).annual_ac_kwh
    );
}

/// The report reads the year the light bake reads, its components closed against the sun at the
/// moment each hour stands for (Decision Record 2.5a). A PVGIS year's beam was derived at another
/// sun than its irradiance stands at, so its closure keeps the global and the diffuse and derives
/// the beam again. The report's figure is the chain's on that closed year, and the chain's on the
/// year as given is another
#[test]
fn the_report_reads_the_year_the_light_bake_reads() {
    let site = fixture_site();
    let plot = fixture_plot();
    let options = chain_options_for(&site, mild_year(), plot.ground_cover);
    let mut pvgis = mild_year().clone();
    pvgis.source = WeatherSourceId::PvgisSarah3;
    pvgis.irradiance_offset_ms = 1_800_000.0;
    pvgis.closure_component = ClosureComponent::Beam;
    let positions = positions_for(&site, &pvgis);
    let closed = resolved_year(&pvgis, &positions);
    // the global and the diffuse stand wherever the beam can be derived, high enough that
    // the quotient is a beam, and the beam moves
    let lit = |hour: usize| positions[hour].apparent_elevation_deg > 20.0;
    let beam_moved = (0..HOURS)
        .filter(|&hour| lit(hour) && closed.dni_w_m2[hour] != pvgis.dni_w_m2[hour])
        .count();
    assert!(beam_moved > HOURS / 10, "{beam_moved} hours moved");
    for hour in (0..HOURS).filter(|&hour| lit(hour)) {
        assert_eq!(closed.ghi_w_m2[hour], pvgis.ghi_w_m2[hour], "hour {hour}");
        assert_eq!(closed.dhi_w_m2[hour], pvgis.dhi_w_m2[hour], "hour {hour}");
    }

    let by_report = pv_energy_report(&site, &plot.arrays, &pvgis, &options);
    let latitude = site.location.latitude_deg;
    let chain_on = |year: &WeatherYear| -> f64 {
        plot.arrays
            .iter()
            .map(|array| {
                run_annual_chain_for(array, year, &positions, &options, latitude).annual_ac_kwh
            })
            .sum()
    };
    assert_eq!(by_report.annual_ac_kwh, chain_on(&closed));
    assert_ne!(by_report.annual_ac_kwh, chain_on(&pvgis));
    // the same hours under every other source's closure, which rewrites the diffuse
    let mut diffuse = pvgis.clone();
    diffuse.closure_component = ClosureComponent::Diffuse;
    assert_ne!(
        pv_energy_report(&site, &plot.arrays, &diffuse, &options).annual_ac_kwh,
        by_report.annual_ac_kwh
    );
}

/// A year writes PVGIS's beam closure into its JSON, as the TypeScript series carries it, and
/// leaves the diffuse out, which a year without the field reads as
#[test]
fn a_year_writes_the_beam_closure_and_leaves_the_diffuse_out() {
    let diffuse = serde_json::to_value(mild_year()).expect("a year writes");
    assert!(diffuse.get("closureComponent").is_none());
    let read: WeatherYear = serde_json::from_value(diffuse).expect("a year without it reads");
    assert_eq!(read.closure_component, ClosureComponent::Diffuse);

    let mut pvgis = mild_year().clone();
    pvgis.closure_component = ClosureComponent::Beam;
    let written = serde_json::to_value(&pvgis).expect("a year writes");
    assert_eq!(written["closureComponent"], "beam");
    let read: WeatherYear = serde_json::from_value(written).expect("a year with it reads");
    assert_eq!(read.closure_component, ClosureComponent::Beam);
}

/// The hour `rustCore.annualChain` writes: the weather's `f32` columns widened, five figures of
/// the SPA narrowed through `f32` as `solarPositionSeries` stores them, and 0 past the end of a
/// short column
#[test]
fn each_hour_is_filled_as_the_browser_fills_it() {
    let positions = fixture_positions();
    let mut weather = mild_year().clone();
    let hours = chain_hours(&weather, positions);
    assert_eq!(hours.len(), HOURS);

    // 17:00 UTC on 22 June is solar noon at UTC-5
    let noon = 24 * 172 + 17;
    let hour = hours[noon];
    let position = positions[noon];
    let narrowed = |value: f64| f64::from(value as f32);
    assert!(position.apparent_elevation_deg > 60.0);
    assert_eq!(hour.sample.utc_millis, weather.irradiance_instants()[noon]);
    assert_eq!(hour.sample.ghi_wm2, f64::from(weather.ghi_w_m2[noon]));
    assert_eq!(hour.sample.dni_wm2, f64::from(weather.dni_w_m2[noon]));
    assert_eq!(hour.sample.dhi_wm2, f64::from(weather.dhi_w_m2[noon]));
    assert_eq!(
        hour.sample.geometric_elevation_deg,
        narrowed(position.geometric_elevation_deg)
    );
    assert_eq!(
        hour.sample.apparent_elevation_deg,
        narrowed(position.apparent_elevation_deg)
    );
    assert_eq!(
        hour.sample.absolute_air_mass,
        narrowed(position.absolute_air_mass)
    );
    assert_eq!(
        hour.sample.extraterrestrial_normal_wm2,
        narrowed(SOLAR_CONSTANT_W_M2 / position.earth_radius_vector_au.powi(2))
    );
    assert_eq!(hour.azimuth_deg, narrowed(position.azimuth_deg));
    assert_eq!(hour.dry_bulb_c, 15.0);
    assert_eq!(hour.wind_speed_ms, 2.0);
    assert_ne!(
        hour.sample.geometric_elevation_deg,
        position.geometric_elevation_deg
    );

    weather.dni_w_m2.truncate(noon);
    let short = chain_hours(&weather, &positions[..HOURS - 1]);
    assert_eq!(short.len(), HOURS - 1);
    assert_eq!(short[noon].sample.dni_wm2, 0.0);
    assert_eq!(short[noon].sample.ghi_wm2, hour.sample.ghi_wm2);
    assert_eq!(short[noon - 1], hours[noon - 1]);
}

#[test]
fn the_observer_stands_at_the_site_or_at_sea_level() {
    let mut site = fixture_site();
    let observer = observer_for(&site);
    assert_eq!(observer.latitude_deg, 42.37);
    assert_eq!(observer.longitude_deg, -71.11);
    assert_eq!(observer.elevation_m, 20.0);
    assert_eq!(observer.pressure_mb, agv_sim::pressure_from_elevation(20.0));
    // the July mean
    assert_eq!(observer.temperature_c, 24.0);

    site.elevation_m = None;
    site.normals.monthly_mean_temp_c.clear();
    let unknown = observer_for(&site);
    assert_eq!(unknown.elevation_m, SEA_LEVEL_M);
    assert_eq!(unknown.pressure_mb, 1013.25);
    assert_eq!(unknown.temperature_c, 12.0);
}

/// The defaults the browser's chain reads, given to the physics, are the physics' own defaults,
/// and a snow series crosses whole
#[test]
fn the_physics_reads_the_options_as_the_browser_sends_them() {
    let ours = physics::PvChainOptions::from(&default_pv_chain_options());
    let theirs = physics::PvChainOptions::default();
    assert_eq!(ours.cell_temperature_model, theirs.cell_temperature_model);
    assert_eq!(ours.faiman, theirs.faiman);
    assert_eq!(ours.sapm, theirs.sapm);
    assert_eq!(ours.gamma_pdc_per_c, theirs.gamma_pdc_per_c);
    assert_eq!(ours.losses, theirs.losses);
    assert_eq!(ours.dc_ac_ratio, theirs.dc_ac_ratio);
    assert_eq!(ours.inverter, theirs.inverter);
    assert_eq!(ours.bifacial, theirs.bifacial);
    assert_eq!(ours.row_shading, theirs.row_shading);
    assert_eq!(ours.ground_albedo, theirs.ground_albedo);
    assert!(ours.snow_cover.is_empty());

    let site = fixture_site();
    let options = PvChainOptions {
        cell_temperature_model: CellTemperatureModel::Sapm,
        bifacial: false,
        ..chain_options_for(&site, mild_year(), GroundCover::StrawMulch)
    };
    let crossed = physics::PvChainOptions::from(&options);
    assert_eq!(
        crossed.cell_temperature_model,
        agv_sim::pv::temperature::CellTemperatureModel::Sapm
    );
    assert!(!crossed.bifacial);
    assert_eq!(crossed.ground_albedo, 0.35);
    assert_eq!(Some(crossed.snow_cover), options.snow_cover);
}

#[test]
fn the_water_series_copies_the_columns_the_balance_reads() {
    let mut weather = mild_year().clone();
    let series = HourlySeries::from(&weather);
    assert_eq!(series.utc_millis, weather.utc_millis);
    assert_eq!(series.ghi_w_m2, weather.ghi_w_m2);
    assert_eq!(series.dry_bulb_c, weather.dry_bulb_c);
    assert_eq!(series.dew_point_c, weather.dew_point_c);
    assert_eq!(series.wind_speed_m_s, weather.wind_speed_m_s);
    assert_eq!(series.pressure_mb, weather.pressure_mb);
    assert_eq!(series.offset_minutes, weather.offset_minutes);
    assert_eq!(series.source, "open-meteo");
    assert_eq!(
        et0_method_for(&series).method,
        Et0Method::Fao56PenmanMonteith
    );

    for (source, id) in [
        (WeatherSourceId::PvgisSarah3, "pvgis-sarah3"),
        (WeatherSourceId::NsrdbPsm3, "nsrdb-psm3"),
        (WeatherSourceId::NasaPower, "nasa-power"),
        (WeatherSourceId::UserUpload, "user-upload"),
    ] {
        weather.source = source;
        assert_eq!(HourlySeries::from(&weather).source, id);
    }
}

#[test]
fn the_report_writes_the_typescript_keys() {
    let report = example_report();
    let written = serde_json::to_value(report).expect("a report serializes");
    assert_keys(
        &written,
        &[
            "arrays",
            "nameplateDcKw",
            "nameplateAcKw",
            "dcAcRatio",
            "annualAcKwh",
            "clippingLossKwh",
            "clippingLossFraction",
            "losses",
            "systemLossFraction",
            "rowShadingLossFraction",
            "bifacialGainFraction",
            "specificYieldKwhPerKwp",
            "annualAcKwhPerM2Land",
            "landAreaM2",
            "reference",
            "energyRatio",
            "provenance",
        ],
    );
    assert_keys(
        &written["arrays"][0],
        &[
            "arrayId",
            "moduleCount",
            "apertureAreaM2",
            "landAreaM2",
            "groundCoverRatio",
            "nameplateDcKw",
            "nameplateAcKw",
            "dcAcRatio",
            "annualPoaKwhPerM2",
            "bifacialGainFraction",
            "rowShadingLossFraction",
            "systemLossFraction",
            "annualDcKwh",
            "annualAcKwh",
            "clippingLossKwh",
            "clippingLossFraction",
            "specificYieldKwhPerKwp",
            "performanceRatio",
            "alternateAcKwh",
        ],
    );
    assert_keys(
        &written["reference"],
        &[
            "groundCoverRatio",
            "tiltDeg",
            "surfaceAzimuthDeg",
            "dcAcRatio",
            "definition",
            "annualAcKwhPerM2Land",
        ],
    );
    assert_keys(
        &written["energyRatio"],
        &[
            "interval",
            "confidence",
            "intervalKind",
            "dominantSource",
            "contributions",
        ],
    );
    assert_keys(
        &written["energyRatio"]["contributions"][0],
        &["source", "halfWidthFraction", "note"],
    );
    assert_eq!(written["energyRatio"]["intervalKind"], "range");
    assert_eq!(written["energyRatio"]["dominantSource"], "optical-geometry");
    assert_eq!(
        written["losses"][6]["component"],
        "light-induced-degradation"
    );
    assert_eq!(written["provenance"][0]["provenance"], "computed");
    // a step with no note writes null, where every step of the chain can have one
    let mut silent = report.provenance[2].clone();
    if let Cited::Computed { caveat, .. } = &mut silent {
        *caveat = None;
    }
    let silent = serde_json::to_value(&silent).expect("serializes");
    assert_eq!(silent["caveat"], Value::Null);
    assert_eq!(written["reference"]["definition"], REFERENCE_DEFINITION);

    let read: PvEnergyReport = serde_json::from_value(written.clone()).expect("and reads back");
    assert_eq!(&read, report);
    assert_eq!(
        canonical(&serde_json::to_value(&read).expect("serializes")),
        canonical(&written)
    );
}

/// `JSON.stringify(DEFAULT_PV_CHAIN_OPTIONS)`, written out from `chain.ts`, `losses.ts`,
/// `temperature.ts`, `inverter.ts` and `dc.ts`, so a default drifting on either side fails here
#[test]
fn the_default_options_write_the_typescript_defaults_and_null_snow() {
    let typescript = json!({
        "cellTemperatureModel": "faiman",
        "faiman": { "u0": 25.0, "u1": 6.84 },
        "sapm": { "a": -3.47, "b": -0.0594, "deltaTC": 3 },
        "gammaPdcPerC": -0.0035,
        "losses": [
            { "component": "soiling", "fraction": 0.02, "label": "Soiling: dust, pollen and bird droppings on the glass" },
            { "component": "shading", "fraction": 0, "label": "Shading: counted in its own line below" },
            { "component": "snow", "fraction": 0, "label": "Snow: modules covered by settled snow" },
            { "component": "mismatch", "fraction": 0.02, "label": "Mismatch: manufacturing spread between series-connected modules" },
            { "component": "wiring", "fraction": 0.02, "label": "Wiring: resistive losses in DC and AC conductors" },
            { "component": "connections", "fraction": 0.005, "label": "Connections: resistive losses at connectors and terminals" },
            { "component": "light-induced-degradation", "fraction": 0.015, "label": "Light-induced degradation: first-hours loss in crystalline silicon" },
            { "component": "nameplate", "fraction": 0.01, "label": "Nameplate rating: measured power below the label value" },
            { "component": "age", "fraction": 0, "label": "Age: cumulative degradation over the years in service" },
            { "component": "availability", "fraction": 0.03, "label": "Availability: time out of service for maintenance and outages" },
        ],
        "dcAcRatio": 1.2,
        "inverter": { "nominalEfficiency": 0.96, "referenceEfficiency": 0.9637 },
        "bifacial": true,
        "rowShading": true,
        "groundAlbedo": 0.2,
        "snowCover": null,
    });
    let defaults = default_pv_chain_options();
    let written = serde_json::to_value(&defaults).expect("options serialize");
    assert_eq!(canonical(&written), canonical(&typescript));
    assert_eq!(written["snowCover"], Value::Null);
    let read: PvChainOptions = serde_json::from_value(typescript).expect("and read");
    assert_eq!(read, defaults);

    // a garden's options carry the series as numbers, one per hour
    let site = fixture_site();
    let options = chain_options_for(&site, mild_year(), GroundCover::Grass);
    let written = serde_json::to_value(&options).expect("options serialize");
    let snow = written["snowCover"].as_array().expect("a snow series");
    assert_eq!(snow.len(), HOURS);
    assert!(snow[24 * 14].as_f64().is_some_and(|cover| cover > 0.5));
}

/// A year as the TypeScript sends it: every `Float32Array` as a plain array of the widened
/// doubles, `precipMm` present or left out
#[test]
fn a_weather_year_round_trips_with_and_without_rain() {
    let dry = json!({
        "source": "open-meteo",
        "utcOffsetHours": -5,
        "irradianceOffsetMs": -1_800_000,
        "utcMillis": [1_609_459_200_000_u64, 1_609_462_800_000_u64, 1_609_466_400_000_u64],
        "ghiWM2": [0, 412.5, 0.10000000149011612],
        "dniWM2": [0, 300.25, 0],
        "dhiWM2": [0, 112.25, 0.10000000149011612],
        "dryBulbC": [-1.5, 15, 15.5],
        "dewPointC": [-4, 6, 6],
        "windSpeedMS": [2, 2, 3.0999999046325684],
        "pressureMb": [1013.25, 1013.25, 1013],
        "offsetMinutes": [-300, -300, -300],
    });
    let mut wet = dry.clone();
    wet["precipMm"] = json!([0, 0.20000000298023224, 1.5]);

    // a year written before the offset existed fails to read, so every year carries the moment its
    // source documents (Decision Record 2.5a)
    let mut old = dry.clone();
    old.as_object_mut()
        .expect("an object")
        .remove("irradianceOffsetMs");
    let refused = serde_json::from_value::<WeatherYear>(old).expect_err("a year without it");
    assert!(
        refused.to_string().contains("irradianceOffsetMs"),
        "{refused}"
    );

    // the TypeScript's whole series reads too, the keys no model here reads dropped
    let mut series = dry.clone();
    series["decomposition"] = json!("passthrough");
    series["timezone"] = json!("Etc/GMT+5");
    series["startUtcMillis"] = json!(1_609_459_200_000_u64);
    series["provenance"] = json!({ "datasetLabel": "synthetic-tmy", "yearsCovered": [2021] });
    let whole: WeatherYear = serde_json::from_value(series).expect("a whole series reads");
    assert_eq!(
        whole,
        serde_json::from_value::<WeatherYear>(dry.clone()).expect("a year reads")
    );

    for (name, source) in [("dry", dry), ("wet", wet)] {
        let year: WeatherYear = serde_json::from_value(source.clone()).expect("a year reads");
        let written = serde_json::to_value(&year).expect("and writes");
        assert_eq!(canonical(&written), canonical(&source), "{name}");
        assert_eq!(year.precip_mm.is_some(), name == "wet");
        assert_eq!(written.get("precipMm").is_some(), name == "wet");
        assert_eq!(year.wind_speed_m_s[2], 3.1_f32);
        assert_eq!(year.ghi_w_m2[2], 0.1_f32);
    }
}

// `src/sim/pv/chain.test.ts`, on its own site, array and year

/// The chain test's site: Amherst, 90 m up, with 12 C in every month
fn chain_site() -> Site {
    let mut site = fixture_site();
    site.label = "Amherst MA".to_owned();
    site.location.longitude_deg = -72.52;
    site.elevation_m = Some(90.0);
    site.normals.monthly_mean_temp_c = vec![12.0; 12];
    site.normals.monthly_min_temp_c = vec![4.0; 12];
    site.normals.monthly_max_temp_c = vec![20.0; 12];
    site.normals.monthly_precip_mm = vec![90.0; 12];
    site.normals.monthly_mean_dli_mol_m2_day = vec![28.0; 12];
    site
}

/// The shipped default array: 3 rows of 12 modules, a 3.524 m collector on a 9 m pitch
fn default_array() -> PvArray {
    serde_json::from_value(json!({
        "id": "array-1",
        "label": "Array 1",
        "geometry": {
            "collectorWidthM": 3.524,
            "pitchM": 9,
            "rowLengthM": 13.6,
            "rowCount": 3,
            "modulesPerRow": 12,
            "clearanceHeightM": 2.5,
            "rowAzimuthDeg": 90,
            "originM": { "xM": 0, "yM": 0 },
        },
        "tracker": { "mode": "fixed", "tiltDeg": 25, "surfaceAzimuthDeg": 180 },
        "module": {
            "widthM": 1.134,
            "heightM": 1.762,
            "nameplateWp": 430,
            "bifacialityFactor": 0.7,
            "transmittanceFraction": 0,
            "rearReflectance": 0.05,
            "backsheet": "glass-glass",
        },
        "derived": {
            "groundCoverRatio": 0.3916,
            "projectedGroundCoverRatio": 0.3549,
            "maxHeightM": 3.99,
            "nameplateDcKw": 30.96,
            "nameplateAcKw": 25.8,
        },
    }))
    .expect("the default array reads")
}

fn chain_year() -> &'static WeatherYear {
    static YEAR: OnceLock<WeatherYear> = OnceLock::new();
    YEAR.get_or_init(|| clear_year(12.0))
}

/// The year the report reads, as `mild_closed` is for the example plot's
fn chain_closed() -> &'static WeatherYear {
    static YEAR: OnceLock<WeatherYear> = OnceLock::new();
    YEAR.get_or_init(|| resolved_year(chain_year(), chain_positions()))
}

fn chain_positions() -> &'static [SolarPosition] {
    static POSITIONS: OnceLock<Vec<SolarPosition>> = OnceLock::new();
    POSITIONS.get_or_init(|| positions_for(&chain_site(), chain_year()))
}

fn chain_run(array: &PvArray, options: &PvChainOptions) -> ArrayEnergy {
    run_annual_chain_for(
        array,
        chain_year(),
        chain_positions(),
        options,
        chain_site().location.latitude_deg,
    )
}

fn default_energy() -> &'static ArrayEnergy {
    static ENERGY: OnceLock<ArrayEnergy> = OnceLock::new();
    ENERGY.get_or_init(|| chain_run(&default_array(), &default_pv_chain_options()))
}

fn chain_ratio(array: &PvArray) -> agv_agro::energy::EnergyRatioResult {
    let options = default_pv_chain_options();
    energy_ratio(
        std::slice::from_ref(array),
        &[chain_run(array, &options)],
        chain_site().location.latitude_deg,
        chain_year(),
        chain_positions(),
        &options,
    )
}

#[test]
fn the_annual_chain_produces_a_plausible_specific_yield_and_a_self_consistent_balance() {
    let energy = default_energy();
    assert!(energy.annual_ac_kwh > 0.0);
    assert!(energy.annual_ac_kwh < energy.annual_dc_kwh);
    assert!(energy.specific_yield_kwh_per_kwp > 600.0);
    assert!(energy.specific_yield_kwh_per_kwp < 2200.0);
    assert!(energy.performance_ratio > 0.5);
    assert!(energy.performance_ratio < 1.0);
}

#[test]
fn the_annual_chain_rates_ac_below_dc_by_the_dc_ac_ratio() {
    let energy = default_energy();
    assert!((energy.nameplate_ac_kw - energy.nameplate_dc_kw / energy.dc_ac_ratio).abs() < 5e-7);
}

/// Perez is fitted against the sea-level air mass and DIRINT against the pressure-corrected one.
/// The chain recomputes the air mass from the zenith, so halving the pressure-corrected series
/// must leave annual AC unchanged
#[test]
fn the_annual_chain_ignores_the_pressure_corrected_air_mass() {
    let thin_air: Vec<SolarPosition> = chain_positions()
        .iter()
        .map(|position| SolarPosition {
            absolute_air_mass: position.absolute_air_mass / 2.0,
            ..*position
        })
        .collect();
    let thin = run_annual_chain_for(
        &default_array(),
        chain_year(),
        &thin_air,
        &default_pv_chain_options(),
        chain_site().location.latitude_deg,
    );
    assert_eq!(thin.annual_ac_kwh, default_energy().annual_ac_kwh);
}

#[test]
fn the_annual_chain_responds_to_tilt_pitch_and_tracking() {
    let options = default_pv_chain_options();
    let mut flat = default_array();
    flat.tracker = TrackerConfig::Fixed {
        tilt_deg: 0.0,
        surface_azimuth_deg: 180.0,
    };
    let mut tight = default_array();
    tight.geometry.pitch_m = 4.5;
    let energy = default_energy();
    assert!((chain_run(&flat, &options).annual_ac_kwh - energy.annual_ac_kwh).abs() >= 0.5);
    assert!(
        chain_run(&tight, &options).row_shading_loss_fraction > energy.row_shading_loss_fraction
    );
}

/// A crop-favoring tracker whose window runs from 0 until 24 tracks through every daylit hour, as
/// the horizontal single-axis mode does, through the same code, so its year is that mode's to the
/// bit. The default window stands it edge-on before 11 and after 3, solar time, and its year makes
/// less
#[test]
fn a_crop_favoring_year_matches_single_axis_over_a_whole_day_and_makes_less_by_default() {
    let options = default_pv_chain_options();
    let on_rows_along_the_axis = |tracker: TrackerConfig| {
        let mut array = default_array();
        array.geometry.row_azimuth_deg = 180.0;
        array.tracker = tracker;
        chain_run(&array, &options)
    };
    let crop_favoring = |track_from_solar_hour: f64, track_until_solar_hour: f64| {
        on_rows_along_the_axis(TrackerConfig::SingleAxisCropFavoring {
            axis_tilt_deg: 0.0,
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking: true,
            track_from_solar_hour,
            track_until_solar_hour,
            panels_above_axis_m: None,
        })
    };
    let single_axis = on_rows_along_the_axis(TrackerConfig::SingleAxisHorizontalNs {
        axis_tilt_deg: 0.0,
        axis_azimuth_deg: 180.0,
        max_rotation_deg: 60.0,
        backtracking: true,
        panels_above_axis_m: None,
    });
    assert_eq!(crop_favoring(0.0, 24.0), single_axis);
    let by_default = crop_favoring(11.0, 15.0).annual_ac_kwh;
    assert!(
        by_default < single_axis.annual_ac_kwh,
        "{by_default} kWh against {}",
        single_axis.annual_ac_kwh
    );
}

#[test]
fn the_annual_chain_clips_only_once_the_array_is_oversized_against_the_inverter() {
    let oversized = chain_run(
        &default_array(),
        &PvChainOptions {
            dc_ac_ratio: 2.0,
            ..default_pv_chain_options()
        },
    );
    assert_eq!(default_energy().clipping_loss_fraction, 0.0);
    assert!(oversized.clipping_loss_fraction > 0.0);
    assert!(oversized.annual_ac_kwh < default_energy().annual_ac_kwh);
}

#[test]
fn the_annual_chain_gains_from_the_rear_side_only_when_bifacial_is_on() {
    let mono = chain_run(
        &default_array(),
        &PvChainOptions {
            bifacial: false,
            ..default_pv_chain_options()
        },
    );
    assert!(default_energy().bifacial_gain_fraction > 0.0);
    assert_eq!(mono.bifacial_gain_fraction, 0.0);
}

/// Zero bifaciality is a one-sided panel, and a higher factor is a bigger gain, monotonically
#[test]
fn the_annual_chain_scales_the_rear_side_gain_with_the_module_bifaciality() {
    let with_factor = |factor: f64| {
        let mut array = default_array();
        array.module.bifaciality_factor = factor;
        chain_run(&array, &default_pv_chain_options()).bifacial_gain_fraction
    };
    assert_eq!(with_factor(0.0), 0.0);
    assert!(with_factor(0.9) > with_factor(0.5));
    assert!(with_factor(0.5) > with_factor(0.2));
}

#[test]
fn the_energy_ratio_states_its_denominator() {
    let result = chain_ratio(&default_array());
    assert_eq!(result.reference.definition, REFERENCE_DEFINITION);
    assert!(result.reference.definition.contains("Dupraz"));
    assert_eq!(
        result.reference.ground_cover_ratio,
        REFERENCE_GROUND_COVER_RATIO
    );
    assert!(result.reference.annual_ac_kwh_per_m2_land > 0.0);
    assert_eq!(result.reference_energies.len(), 1);
}

/// The reference runs at its own DC:AC ratio whatever the garden's is, through both models
#[test]
fn the_energy_ratio_runs_the_reference_at_its_own_dc_ac_ratio() {
    let array = default_array();
    let latitude = chain_site().location.latitude_deg;
    let options = PvChainOptions {
        dc_ac_ratio: 2.0,
        ..default_pv_chain_options()
    };
    let result = energy_ratio(
        std::slice::from_ref(&array),
        &[chain_run(&array, &options)],
        latitude,
        chain_year(),
        chain_positions(),
        &options,
    );
    assert_eq!(result.reference.dc_ac_ratio, REFERENCE_DC_AC_RATIO);
    assert_eq!(
        result.reference_energies[0].dc_ac_ratio,
        REFERENCE_DC_AC_RATIO
    );
    let (midpoint, spread) = measured_ratio(
        std::slice::from_ref(&array),
        &options,
        latitude,
        chain_year(),
        chain_positions(),
    );
    assert_eq!(result.ratio.contributions[2].half_width_fraction, spread);
    let widened = result
        .ratio
        .contributions
        .iter()
        .fold(midpoint, |lower, term| {
            lower * (1.0 - term.half_width_fraction)
        });
    assert_eq!(result.ratio.interval.lower, widened);
}

#[test]
fn the_energy_ratio_builds_the_sole_use_reference_on_the_same_land_with_the_same_modules() {
    let array = default_array();
    let latitude = chain_site().location.latitude_deg;
    let reference = reference_array(&array, latitude);
    assert_eq!(reference.module, array.module);
    assert!(
        (reference.geometry.collector_width_m / reference.geometry.pitch_m
            - REFERENCE_GROUND_COVER_RATIO)
            .abs()
            < 5e-7
    );
    assert!(matches!(reference.tracker, TrackerConfig::Fixed { .. }));
    assert!((reference_tilt_deg(latitude) - 35.0).abs() < 5e-7);
}

#[test]
fn the_energy_ratio_sits_near_1_for_a_default_array_and_falls_as_it_thins() {
    let result = chain_ratio(&default_array());
    assert!(result.ratio.interval.lower > 0.7);
    assert!(result.ratio.interval.upper < 1.3);
    let mut wide = default_array();
    wide.geometry.pitch_m = 18.0;
    let sparse = chain_ratio(&wide);
    assert!(sparse.ratio.interval.upper < result.ratio.interval.lower);
}

#[test]
fn the_energy_ratio_explains_its_own_width_with_named_contributions() {
    let result = chain_ratio(&default_array());
    assert!(result.ratio.contributions.len() >= 3);
    for contribution in &result.ratio.contributions {
        assert!(contribution.note.chars().count() > 20);
        assert!(contribution.half_width_fraction >= 0.0);
    }
    assert!(result.ratio.interval.upper > result.ratio.interval.lower);
}

fn chain_report() -> &'static PvEnergyReport {
    static REPORT: OnceLock<PvEnergyReport> = OnceLock::new();
    REPORT.get_or_init(|| {
        pv_energy_report(
            &chain_site(),
            &[default_array()],
            chain_year(),
            &default_pv_chain_options(),
        )
    })
}

#[test]
fn the_energy_report_rolls_the_plot_up_with_an_ac_nameplate_and_a_loss_stack() {
    let report = chain_report();
    assert!((report.nameplate_ac_kw - report.nameplate_dc_kw / report.dc_ac_ratio).abs() < 5e-7);
    assert_eq!(report.losses, default_pv_chain_options().losses);
    assert!(report.system_loss_fraction > 0.0);
    assert!(report.annual_ac_kwh_per_m2_land > 0.0);
    let read_by_the_report = run_annual_chain_for(
        &default_array(),
        chain_closed(),
        chain_positions(),
        &default_pv_chain_options(),
        chain_site().location.latitude_deg,
    );
    assert_eq!(report.arrays[0], read_by_the_report);
}

#[test]
fn the_energy_report_carries_the_provenance_of_every_model_stage() {
    let report = chain_report();
    assert_eq!(report.provenance, pv_chain_provenance());
    for entry in &report.provenance {
        assert!(!computed(entry).1.is_empty());
    }
}

/// The energy panel prints every line to a grower, so no entry may say its primary reference is
/// missing, and every one names a real citekey
#[test]
fn the_chain_names_a_real_citekey_for_every_stage() {
    for entry in pv_chain_provenance() {
        let (value, citations, _, caveat) = computed(&entry);
        assert!(!citations.is_empty(), "{value}");
        let text = format!("{value} {}", caveat.unwrap_or("")).to_lowercase();
        for missing in ["not yet in", "no citekey", "missing primary"] {
            assert!(!text.contains(missing), "{value}");
        }
    }
}

#[test]
fn the_chain_covers_every_stage_it_actually_runs_the_ground_included() {
    let models: Vec<String> = pv_chain_provenance()
        .iter()
        .map(|entry| computed(entry).2.to_owned())
        .collect();
    for stage in [
        "faiman-2008",
        "pvwatts-v5-dc",
        "pvwatts-v5-inverter",
        "pvwatts-v5-losses",
        "infinite-sheds-both-faces",
        "pvwatts-v5-module-cover",
        "martinez-shaded-blocks",
        "ground-cover-albedo-with-seasonal-snow",
    ] {
        assert!(models.iter().any(|model| model == stage), "{stage}");
    }
}

// `src/sim/pv/ground-albedo.test.ts`, on its own site with Amherst's real normals

/// Amherst's real 1991-2020 normals, a site with a winter that lies
const AMHERST_TEMP_C: [f64; 12] = [
    -3.9, -2.8, 1.5, 8.0, 14.2, 19.4, 22.5, 21.5, 17.5, 10.9, 4.9, -0.5,
];
const AMHERST_PRECIP_MM: [f64; 12] = [
    86.3, 76.5, 100.0, 94.5, 81.7, 90.3, 82.1, 88.3, 98.5, 110.9, 83.7, 105.5,
];

fn albedo_site() -> Site {
    let mut site = chain_site();
    site.normals.monthly_mean_temp_c = AMHERST_TEMP_C.to_vec();
    site.normals.monthly_precip_mm = AMHERST_PRECIP_MM.to_vec();
    site
}

fn albedo_positions() -> &'static [SolarPosition] {
    static POSITIONS: OnceLock<Vec<SolarPosition>> = OnceLock::new();
    POSITIONS.get_or_init(|| positions_for(&albedo_site(), chain_year()))
}

fn albedo_run(array: &PvArray, albedo: f64, snow_cover: Option<Vec<f32>>) -> ArrayEnergy {
    let options = PvChainOptions {
        ground_albedo: albedo,
        snow_cover,
        ..default_pv_chain_options()
    };
    run_annual_chain_for(
        array,
        chain_year(),
        albedo_positions(),
        &options,
        albedo_site().location.latitude_deg,
    )
}

fn year_at(albedo: f64) -> ArrayEnergy {
    albedo_run(&default_array(), albedo, None)
}

fn amherst_snow() -> Vec<f32> {
    snow_cover_series(
        &AMHERST_TEMP_C,
        &AMHERST_PRECIP_MM,
        &chain_year().utc_millis,
    )
}

fn with_winter(albedo: f64) -> ArrayEnergy {
    albedo_run(&default_array(), albedo, Some(amherst_snow()))
}

#[test]
fn the_ground_cover_moves_the_year_by_about_a_tenth_between_the_darkest_and_the_brightest() {
    let darkest = year_at(GroundCover::BareSoil.albedo()).annual_ac_kwh;
    let brightest = year_at(GroundCover::LightGravel.albedo()).annual_ac_kwh;
    assert!(brightest / darkest - 1.0 > 0.1);
}

#[test]
fn the_ground_cover_raises_the_year_monotonically_with_the_albedo_at_every_cover() {
    let mut ordered: Vec<f64> = GroundCover::ALL
        .iter()
        .map(|cover| cover.albedo())
        .collect();
    ordered.sort_by(f64::total_cmp);
    let years: Vec<f64> = ordered
        .iter()
        .map(|&albedo| year_at(albedo).annual_ac_kwh)
        .collect();
    for (pair, albedos) in years.windows(2).zip(ordered.windows(2)) {
        assert!(pair[1] > pair[0], "{} over {}", albedos[1], albedos[0]);
    }
}

/// The front face sees the ground through at most (1 - cos tilt) / 2 of its view, less where the
/// row ahead stands in the way, under 5% of the hemisphere at 25 degrees, so nearly all of the
/// movement is rear-side
#[test]
fn the_ground_cover_lands_almost_entirely_on_the_backs_of_the_panels() {
    // the year's light per square meter of module, split into its front and its back, from the
    // total and the back's share of the front
    let faces = |year: &ArrayEnergy| {
        let front = year.annual_poa_kwh_per_m2 / (1.0 + year.bifacial_gain_fraction);
        (front, year.annual_poa_kwh_per_m2 - front)
    };
    let (dark_front, dark_back) = faces(&year_at(GroundCover::BareSoil.albedo()));
    let (bright_front, bright_back) = faces(&year_at(GroundCover::LightGravel.albedo()));
    let back_gain = bright_back - dark_back;
    let share = back_gain / (back_gain + bright_front - dark_front);
    assert!(share > 0.9, "{share}");
}

#[test]
fn the_ground_cover_changes_nothing_when_the_modules_have_no_rear_cells() {
    let mut mono = default_array();
    mono.module.bifaciality_factor = 0.0;
    for cover in [GroundCover::LightGravel, GroundCover::BareSoil] {
        assert_eq!(
            albedo_run(&mono, cover.albedo(), None).bifacial_gain_fraction,
            0.0
        );
    }
}

/// 0.20 is the value PVWatts v5 assumes when the ground is unknown, and so is the chain's own
/// default albedo
#[test]
fn the_default_cover_carries_exactly_the_0_20_the_app_assumed_before_it_was_a_choice() {
    assert_eq!(GroundCover::DEFAULT.albedo(), 0.2);
    assert_eq!(default_pv_chain_options().ground_albedo, 0.2);
    assert_eq!(GroundCover::SNOW_ALBEDO, agv_sim::snow::SNOW_ALBEDO);
}

/// `GROUND_COVERS` and `GROUND_COVER_ALBEDO` from `src/types/ground.ts`, in their order
#[test]
fn the_covers_and_their_albedos_are_the_typescript_table() {
    let table: Vec<(Value, f64)> = GroundCover::ALL
        .iter()
        .map(|cover| {
            (
                serde_json::to_value(cover).expect("a cover"),
                cover.albedo(),
            )
        })
        .collect();
    assert_eq!(
        table,
        [
            (json!("bare-soil"), 0.13),
            (json!("grass"), 0.2),
            (json!("wood-chip"), 0.15),
            (json!("straw-mulch"), 0.35),
            (json!("light-gravel"), 0.45),
        ]
    );
}

#[test]
fn the_winter_raises_the_year_at_a_site_whose_winters_lie() {
    let bare = year_at(GroundCover::Grass.albedo()).annual_ac_kwh;
    let wintered = with_winter(GroundCover::Grass.albedo()).annual_ac_kwh;
    assert!(wintered > bare);
    assert!(wintered / bare - 1.0 > 0.01);
}

#[test]
fn the_winter_changes_nothing_where_nothing_is_known_about_it() {
    assert_eq!(default_pv_chain_options().snow_cover, None);
    let asked = albedo_run(&default_array(), GroundCover::Grass.albedo(), None);
    assert_eq!(
        asked.annual_ac_kwh,
        year_at(GroundCover::Grass.albedo()).annual_ac_kwh
    );
    // and an all-zero series, the browser's stand-in for none, is the same year to the bit
    let zeros = albedo_run(
        &default_array(),
        GroundCover::Grass.albedo(),
        Some(vec![0.0; HOURS]),
    );
    assert_eq!(zeros, asked);
}

/// Snow whitens a dark cover further than a bright one, because it's replacing more, so the
/// spread between the covers narrows over a winter
#[test]
fn the_winter_narrows_the_gap_between_the_darkest_and_the_brightest_cover() {
    let bare_spread = year_at(GroundCover::LightGravel.albedo()).annual_ac_kwh
        / year_at(GroundCover::BareSoil.albedo()).annual_ac_kwh;
    let winter_spread = with_winter(GroundCover::LightGravel.albedo()).annual_ac_kwh
        / with_winter(GroundCover::BareSoil.albedo()).annual_ac_kwh;
    assert!(winter_spread < bare_spread);
}
