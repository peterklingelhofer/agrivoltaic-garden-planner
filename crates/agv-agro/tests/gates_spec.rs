//! The climate gate, the light gate, the soil and water stage and the ECOCROP membership functions
//! held to the TypeScript they were ported from.
//!
//! Every case of `src/recommend/membership.test.ts`, `stages/climate-gate.test.ts`,
//! `stages/light-gate.test.ts` and `stages/soil-water.test.ts` is here one to one, under the same
//! name and in the same order, with the checks the brief adds after each file's cases. The crops
//! come from `data/crops.resolved.json` and the default site, bed light and season light from
//! `tests/fixtures/`, read with `include_str!` because the library never reads a file. The
//! testkit's other fixtures, Phoenix and Pune, and the sites, beds and lights the tests build
//! inline are built here from the same figures. `toBeCloseTo(x, n)` is `assert_close_to(actual, x,
//! n)`, which passes inside the same half unit of the nth decimal bun's matcher does, and every
//! expected sentence is the TypeScript's template filled in by hand

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::OnceLock;

use agv_agro::cited::Cited;
use agv_agro::clock::day_label;
use agv_agro::recommend;
use agv_agro::stages::{
    chill_gate, climate_fit, climate_gate, cold_winter_gate, cycle_length_membership, dli_fit,
    drought_penalty_for, dryness_of, ecocrop_gate, ecocrop_membership, growing_season_mean_temp_c,
    growing_window_for, hard_ph_envelope, hardiness_gate, is_perennial, koppen_membership,
    light_for_crop, light_gate, mirror_growing_window, photoperiod_gate, season_gdd_available,
    season_gdd_gate, season_length_days, season_light_for, shade_benefit_bonus,
    shade_benefit_bonus_claim, short_days_from, soil_water_stage, trapezoid_membership,
    EcocropObservation, GateOutcome, LightGateOutcome, MembershipScore, SoilWaterOutcome,
    CHILL_CEILING_C, CYCLE_MEMBERSHIP_AT_GMIN, ECOCROP_PARAMETERS, MAX_SHADE_BENEFIT_BONUS, PASSED,
};
use agv_agro::types::{
    Bed, BedLight, BedLightAtHeight, ByPercentile, ChillMetric, ChillRequirement, Crop,
    CycleLength, EcocropEnvelope, EcocropParameter, ExceedancePercentile, FrostExceedanceCurve,
    GrowingWindow, HardinessRating, Irrigation, IrrigationMethod, LifeCycle, LightHomogeneity,
    LimitingFactor, LimitingFactorKind, PhotoperiodRefusal, PhotoperiodResponse,
    PhotoperiodTrigger, PipelineStage, RasterQuality, SeasonLight, Site, SkySubdivision,
    SoilSource, Trapezoid,
};
use serde::Deserialize;
use serde_json::{json, Value};

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");
const BED_LIGHT: &str = include_str!("fixtures/bed-light.json");
const SEASON_LIGHT: &str = include_str!("fixtures/season-light.json");

const P20: ExceedancePercentile = ExceedancePercentile::P20;
const P50: ExceedancePercentile = ExceedancePercentile::P50;

/// The resolved catalog's crops, read here because the library never reads a file
#[derive(Deserialize)]
struct ResolvedCatalog {
    crops: Vec<Crop>,
}

fn catalog() -> &'static [Crop] {
    static CROPS: OnceLock<Vec<Crop>> = OnceLock::new();
    CROPS.get_or_init(|| {
        serde_json::from_str::<ResolvedCatalog>(CATALOG)
            .expect("data/crops.resolved.json reads as the resolved catalog")
            .crops
    })
}

/// `need(catalog, id)` from the TypeScript tests
fn need(id: &str) -> &'static Crop {
    catalog()
        .iter()
        .find(|crop| crop.id == id)
        .unwrap_or_else(|| panic!("missing fixture crop {id}"))
}

/// `expect(actual).toBeCloseTo(expected, digits)`: inside half a unit of the `digits`th decimal
fn assert_close_to(actual: f64, expected: f64, digits: i32) {
    assert!(
        (actual - expected).abs() < 10f64.powi(-digits) / 2.0,
        "{actual} isn't {expected} to {digits} places"
    );
}

/// Equal but for the last bits, for a figure worked out by hand in another order
fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "{actual} isn't {expected}"
    );
}

/// `outcome.limiting?.cause`
fn cause_of(limiting: &Option<LimitingFactor>) -> Option<&LimitingFactorKind> {
    limiting.as_ref().map(|factor| &factor.cause)
}

/// `outcome.limiting?.explanation`, empty where there's no factor, so a sentence check fails
fn explanation_of(limiting: &Option<LimitingFactor>) -> &str {
    limiting
        .as_ref()
        .map_or("", |factor| factor.explanation.as_str())
}

/// `outcome.limiting?.membership`, NaN where there's no factor, so a closeness check fails
fn membership_of(limiting: &Option<LimitingFactor>) -> f64 {
    limiting
        .as_ref()
        .map_or(f64::NAN, |factor| factor.membership)
}

/// The whole factor: the stage, the cause, how close the crop came and the sentence
fn assert_factor(
    limiting: &Option<LimitingFactor>,
    stage: PipelineStage,
    cause: LimitingFactorKind,
    membership: f64,
    explanation: &str,
) {
    let factor = limiting.as_ref().expect("the stage gives a factor");
    assert_eq!(factor.stage, stage);
    assert_eq!(factor.cause, cause);
    assert_close(factor.membership, membership);
    assert_eq!(factor.explanation, explanation);
}

fn ecocrop_temperature() -> LimitingFactorKind {
    LimitingFactorKind::FaoEcocrop {
        parameter: EcocropParameter::Temperature,
    }
}

fn photoperiod(reason: PhotoperiodRefusal) -> LimitingFactorKind {
    LimitingFactorKind::Photoperiod { reason }
}

/// `Math.max(...site.normals.monthlyMeanTempC)`
fn hottest(site: &Site) -> f64 {
    site.normals
        .monthly_mean_temp_c
        .iter()
        .fold(f64::NEG_INFINITY, |hottest, &month| hottest.max(month))
}

/// `Math.min(...site.normals.monthlyMeanTempC)`
fn coldest(site: &Site) -> f64 {
    site.normals
        .monthly_mean_temp_c
        .iter()
        .fold(f64::INFINITY, |coldest, &month| coldest.min(month))
}

// The testkit's sites

/// `siteFixture(overrides)` from `src/recommend/testkit.ts`. `tests/fixtures/site.json` is
/// `siteFixture()` itself, and each layer's top-level keys go over it in turn, the shallow spread
/// the testkit makes
fn site_with(layers: &[Value]) -> Site {
    let mut site: Value = serde_json::from_str(SITE).expect("site.json is JSON");
    for layer in layers {
        for (key, value) in layer
            .as_object()
            .expect("a layer of overrides is an object")
        {
            site[key.as_str()] = value.clone();
        }
    }
    serde_json::from_value(site).expect("the fixture site reads as a site")
}

fn site_fixture() -> Site {
    site_with(&[])
}

/// The `location` the tests hand `siteFixture` and `frostFreeSiteFixture`
fn location(latitude_deg: f64, longitude_deg: f64) -> Value {
    json!({ "location": { "latitudeDeg": latitude_deg, "longitudeDeg": longitude_deg } })
}

/// `seasonAtEveryLevel(base4C, base10C)` of the testkit: the same degree-days at every frost risk
fn season_at_every_level(base_4c: impl Into<f64>, base_10c: impl Into<f64>) -> Value {
    let season = json!({ "base4C": base_4c.into(), "base10C": base_10c.into() });
    json!({ "10": season, "20": season, "30": season, "40": season, "50": season })
}

const PHOENIX_MEAN_TEMP_C: [f64; 12] = [
    13.0, 15.0, 18.0, 23.0, 28.0, 33.0, 35.0, 34.0, 31.0, 24.0, 17.0, 12.0,
];

/// `hotDesertSiteFixture()`'s overrides. Phoenix: hot, bright, frost-free from day 40 to day 334,
/// dry enough that the water-limitation pathways are all live, and lethal in July to anything that
/// can't leave the bed. Soil and pH stay the default site's
fn phoenix() -> Value {
    let min_temp_c = PHOENIX_MEAN_TEMP_C.map(|mean| mean - 8.0);
    let max_temp_c = PHOENIX_MEAN_TEMP_C.map(|mean| mean + 8.0);
    json!({
        "id": "test-desert-site",
        "label": "Phoenix",
        "location": { "latitudeDeg": 33.45, "longitudeDeg": -112.07 },
        "elevationM": 337,
        "timezone": "America/Phoenix",
        "utcOffsetHours": -7,
        "koppenCode": "BWh",
        "botanicalArea": null,
        "hardiness": [{ "scheme": "usda-2023", "extremeMinTempC": -3, "zoneLabel": "9b" }],
        "heatDaysAbove30C": 167,
        "normals": {
            "monthlyMeanTempC": PHOENIX_MEAN_TEMP_C,
            "monthlyMinTempC": min_temp_c,
            "monthlyMaxTempC": max_temp_c,
            "monthlyPrecipMm": [20, 20, 25, 8, 3, 1, 25, 25, 18, 15, 15, 25],
            "monthlyMeanDliMolM2Day": [24, 32, 42, 52, 58, 60, 55, 50, 45, 35, 26, 22],
            "heatDaysAbove30C": 167,
            "normalsPeriod": "1991-2020",
            "source": "open-meteo",
        },
        "chill": {
            "chillingHours": 180,
            "utahChillUnits": 150,
            "dynamicChillPortions": 14,
            "seasonStart": 320,
            "seasonEnd": 45,
        },
        "frost": [{
            "frostFree": { "10": false, "20": false, "30": false, "40": false, "50": false },
            "frostYears": 30,
            "thresholdC": 0,
            "lastSpringFreeze": { "10": 45, "20": 40, "30": 38, "40": 36, "50": 35 },
            "firstFallFreeze": { "10": 320, "20": 327, "30": 330, "40": 332, "50": 334 },
            "frostFreeDays": { "10": 275, "20": 287, "30": 292, "40": 296, "50": 299 },
        }],
        "seasonGdd": season_at_every_level(6800, 5200),
        "waterLimitation": {
            "index": 0.9,
            "band": {
                "interval": { "lower": 0.85, "upper": 0.95 },
                "confidence": 0.8,
                "intervalKind": "confidence",
                "dominantSource": "soil-water",
                "contributions": [],
            },
            "aridityIndex": 0.05,
            "referenceEtMm": 2200,
            "rainfallMm": 200,
            "method": "fao56-penman-monteith",
            "fallbackReason": null,
            "limited": true,
        },
    })
}

fn hot_desert_site_fixture() -> Site {
    site_with(&[phoenix()])
}

const PUNE_MEAN_TEMP_C: [f64; 12] = [
    21.0, 23.0, 27.0, 30.0, 30.0, 27.0, 25.0, 24.0, 25.0, 25.0, 22.0, 20.0,
];

/// `frostFreeSiteFixture()`'s overrides. Pune: a northern tropical site with no frost in the
/// record, a monsoon holding most of the year's rain, and light that dips under the monsoon cloud
fn pune() -> Value {
    let min_temp_c = PUNE_MEAN_TEMP_C.map(|mean| mean - 8.0);
    let max_temp_c = PUNE_MEAN_TEMP_C.map(|mean| mean + 8.0);
    json!({
        "id": "test-frost-free-site",
        "label": "Pune",
        "location": { "latitudeDeg": 18.52, "longitudeDeg": 73.86 },
        "elevationM": 560,
        "timezone": "Asia/Kolkata",
        "utcOffsetHours": 5.5,
        "koppenCode": "Aw",
        "botanicalArea": null,
        "hardiness": [{ "scheme": "usda-2023", "extremeMinTempC": 8, "zoneLabel": "11b" }],
        "heatDaysAbove30C": 150,
        "normals": {
            "monthlyMeanTempC": PUNE_MEAN_TEMP_C,
            "monthlyMinTempC": min_temp_c,
            "monthlyMaxTempC": max_temp_c,
            "monthlyPrecipMm": [2, 1, 3, 10, 35, 130, 190, 110, 130, 80, 30, 5],
            "monthlyMeanDliMolM2Day": [30, 36, 42, 46, 46, 30, 24, 25, 32, 36, 32, 28],
            "heatDaysAbove30C": 150,
            "normalsPeriod": "1991-2020",
            "source": "open-meteo",
        },
        "chill": {
            "chillingHours": 0,
            "utahChillUnits": -400,
            "dynamicChillPortions": 2,
            "seasonStart": 305,
            "seasonEnd": 59,
        },
        // `frostExceedanceCurve(dailyMinimaFixture(16, 8, false), 0)`: thirty years whose daily
        // minima never fall below 8 C, so every year keeps the sentinel pair, day 1 and day 365,
        // and every percentile reads frost-free over the whole year
        "frost": [{
            "thresholdC": 0,
            "lastSpringFreeze": { "10": 1, "20": 1, "30": 1, "40": 1, "50": 1 },
            "firstFallFreeze": { "10": 365, "20": 365, "30": 365, "40": 365, "50": 365 },
            "frostFreeDays": { "10": 365, "20": 365, "30": 365, "40": 365, "50": 365 },
            "frostFree": { "10": true, "20": true, "30": true, "40": true, "50": true },
            "frostYears": 0,
        }],
        "seasonGdd": season_at_every_level(7500, 5300),
        "waterLimitation": {
            "index": 0.5,
            "band": {
                "interval": { "lower": 0.45, "upper": 0.55 },
                "confidence": 0.8,
                "intervalKind": "confidence",
                "dominantSource": "soil-water",
                "contributions": [],
            },
            "aridityIndex": 0.45,
            "referenceEtMm": 1600,
            "rainfallMm": 726,
            "method": "fao56-penman-monteith",
            "fallbackReason": null,
            "limited": true,
        },
    })
}

/// `frostFreeSiteFixture(overrides)`
fn frost_free_site_fixture(overrides: Value) -> Site {
    site_with(&[pune(), overrides])
}

fn by_percentile<T: Copy>([p10, p20, p30, p40, p50]: [T; 5]) -> ByPercentile<T> {
    ByPercentile {
        p10,
        p20,
        p30,
        p40,
        p50,
    }
}

/// `everyPercentile(value)` from `light-gate.test.ts`
fn every<T: Copy>(value: T) -> ByPercentile<T> {
    by_percentile([value; 5])
}

// The testkit's bed and bed light

/// `bedFixture('bed-a')` from the testkit: 4 by 3 m of loam on drip, with 1.5 m of soil and raised
/// 0.3 m
fn bed_fixture() -> Bed {
    serde_json::from_value(json!({
        "id": "bed-a",
        "label": "bed-a",
        "footprint": {
            "exterior": [
                { "xM": 0, "yM": 0 },
                { "xM": 4, "yM": 0 },
                { "xM": 4, "yM": 3 },
                { "xM": 0, "yM": 3 },
            ],
            "holes": [],
        },
        "areaM2": 12,
        "soil": {
            "phUnits": 6.5,
            "textureClass": "loam",
            "drainage": "well",
            "effectiveDepthM": 1.5,
            "organicMatterFraction": 0.04,
            "sourceId": "user",
        },
        "irrigation": { "method": "drip", "available": true, "appliedMmPerYear": 400 },
        "raisedHeightM": 0.3,
        "modifiers": [],
        "waterHarvesting": [],
        "plantings": [],
    }))
    .expect("the testkit's bed reads")
}

/// The testkit's temperate open-sky shape, peaking at 36 in July
const SUMMER_SHAPE: [f64; 12] = [
    4.0, 7.0, 12.0, 20.0, 28.0, 34.0, 36.0, 32.0, 24.0, 14.0, 6.0, 3.0,
];

/// `openSkyDli(peak)`
fn open_sky_dli(peak: f64) -> [f64; 12] {
    SUMMER_SHAPE.map(|value| (value / 36.0) * peak)
}

/// `bedLightFixture(bedId, rsr, 36, open)`: every under-array month is the open sky's times one
/// minus `rsr`, all of it from the bake
fn bed_light_fixture(bed_id: &str, rsr: f64, open: [f64; 12]) -> BedLight {
    let under = open.map(|value| value * (1.0 - rsr));
    BedLight {
        bed_id: bed_id.to_owned(),
        raised_height_m: 0.35,
        cell_count: 400,
        monthly_mean_dli_mol_m2_day: under,
        monthly_baked_mean_dli_mol_m2_day: under,
        monthly_min_dli_mol_m2_day: under.map(|value| value * 0.9),
        monthly_open_sky_dli_mol_m2_day: open,
        monthly_rsr: [rsr; 12],
        annual_mean_dli_mol_m2_day: under.iter().fold(0.0, |total, value| total + value) / 12.0,
        sky_view_factor: 1.0 - rsr,
        homogeneity: LightHomogeneity {
            coefficient_of_variation: 0.15,
            min_over_mean: 0.8,
        },
        at_heights: Vec::new(),
        quality: RasterQuality {
            subdivision: SkySubdivision::ReinhartMf2,
            sun_direction_count: 780,
            substeps_per_hour: 4,
            par_fraction: 0.45,
            photon_conversion_umol_per_j: 4.57,
            interreflection_applied: true,
            seasonal_par_half_width_fraction: 0.1,
        },
    }
}

/// `SURROUNDINGS_SHADE.open` and `SURROUNDINGS_SHADE['partly-sheltered']` from
/// `src/recommend/surroundings.ts`
const OPEN: f64 = 0.0;
const PARTLY_SHELTERED: f64 = 0.3;

/// `shadedBySurroundings(light, share)` from `src/recommend/surroundings.ts`: the under-array
/// figures dimmed by the surroundings' share, with the open sky and the bake's own mean left as
/// they were. A share of 0 gives the light back unchanged
fn shaded_by_surroundings(light: &BedLight, share: f64) -> BedLight {
    if share == 0.0 {
        return light.clone();
    }
    let keep = 1.0 - share;
    BedLight {
        monthly_mean_dli_mol_m2_day: light.monthly_mean_dli_mol_m2_day.map(|value| value * keep),
        monthly_min_dli_mol_m2_day: light.monthly_min_dli_mol_m2_day.map(|value| value * keep),
        monthly_rsr: light.monthly_rsr.map(|rsr| 1.0 - (1.0 - rsr) * keep),
        annual_mean_dli_mol_m2_day: light.annual_mean_dli_mol_m2_day * keep,
        ..light.clone()
    }
}

// membership.test.ts

fn shape(a: f64, b: f64, c: f64, d: f64) -> Trapezoid {
    Trapezoid {
        absolute_min: a,
        optimum_min: b,
        optimum_max: c,
        absolute_max: d,
    }
}

fn codes(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|code| (*code).to_owned()).collect()
}

/// The test file's own envelope
fn envelope() -> EcocropEnvelope {
    EcocropEnvelope {
        temperature_c: shape(8.0, 18.0, 27.0, 35.0),
        annual_rainfall_mm: shape(400.0, 600.0, 1400.0, 2800.0),
        soil_ph: shape(5.0, 6.0, 7.2, 8.0),
        cycle_length_days: CycleLength {
            min: 55.0,
            max: 150.0,
        },
        koppen_codes: codes(&["Cfa", "Dfa"]),
        citations: codes(&["fao-ecocrop"]),
    }
}

/// The test file's `observation`
fn observation() -> EcocropObservation {
    EcocropObservation {
        mean_temp_c: 22.0,
        annual_rainfall_mm: 1000.0,
        season_length_days: 200.0,
        koppen_code: "Dfa".to_owned(),
    }
}

// trapezoid membership

#[test]
fn is_zero_outside_the_absolute_bounds_and_one_across_the_optimum() {
    let shape10 = shape(10.0, 20.0, 30.0, 40.0);
    assert_eq!(trapezoid_membership(5.0, &shape10), 0.0);
    assert_eq!(trapezoid_membership(45.0, &shape10), 0.0);
    assert_eq!(trapezoid_membership(25.0, &shape10), 1.0);
}

#[test]
fn ramps_linearly_on_both_shoulders() {
    let shape10 = shape(10.0, 20.0, 30.0, 40.0);
    assert_close_to(trapezoid_membership(15.0, &shape10), 0.5, 2);
    assert_close_to(trapezoid_membership(35.0, &shape10), 0.5, 2);
}

#[test]
fn always_lands_inside_the_unit_interval() {
    let shape10 = shape(10.0, 20.0, 30.0, 40.0);
    let mut value = -20.0;
    while value <= 60.0 {
        let membership = trapezoid_membership(value, &shape10);
        assert!(
            (0.0..=1.0).contains(&membership),
            "{value} reads {membership}"
        );
        value += 0.5;
    }
}

#[test]
fn tolerates_a_degenerate_shoulder() {
    assert_eq!(
        trapezoid_membership(15.0, &shape(10.0, 10.0, 30.0, 40.0)),
        1.0
    );
    // a zero-width upper shoulder collapses to the plateau edge
    assert_eq!(
        trapezoid_membership(35.0, &shape(10.0, 20.0, 40.0, 40.0)),
        1.0
    );
    assert_eq!(
        trapezoid_membership(40.0, &shape(10.0, 20.0, 40.0, 40.0)),
        0.0
    );
}

/// The brief's corners and ramps: 0 at both feet, 1 at both shoulders, and a quarter of the way
/// along each ramp, where the arithmetic is exact. On a shoulder of zero width the foot and the
/// plateau meet, and the foot wins, since the absolute bounds are tested first
#[test]
fn the_trapezoid_reads_its_four_corners_and_both_ramps() {
    let shape10 = shape(10.0, 20.0, 30.0, 40.0);
    for (value, membership) in [
        (10.0, 0.0),
        (20.0, 1.0),
        (30.0, 1.0),
        (40.0, 0.0),
        (12.5, 0.25),
        (17.5, 0.75),
        (32.5, 0.75),
        (37.5, 0.25),
    ] {
        assert_eq!(trapezoid_membership(value, &shape10), membership, "{value}");
    }
    assert_eq!(
        trapezoid_membership(10.0, &shape(10.0, 10.0, 30.0, 40.0)),
        0.0
    );
}

// cycle length membership

#[test]
fn rewards_a_season_that_comfortably_exceeds_the_maximum_cycle() {
    assert_eq!(cycle_length_membership(200.0, 55.0, 150.0), 1.0);
    assert_close_to(cycle_length_membership(55.0, 55.0, 150.0), 0.8, 2);
    assert_eq!(cycle_length_membership(20.0, 55.0, 150.0), 0.0);
}

/// The brief's ramp, on the test envelope's GMIN of 55 and GMAX of 150: nothing at seven tenths of
/// GMIN, 0.8 at GMIN and 1 at GMAX, with straight lines between
#[test]
fn the_cycle_ramp_reads_nothing_at_seven_tenths_of_gmin_and_rises_through_gmin_to_gmax() {
    assert_eq!(cycle_length_membership(0.7 * 55.0, 55.0, 150.0), 0.0);
    assert_eq!(
        cycle_length_membership(55.0, 55.0, 150.0),
        CYCLE_MEMBERSHIP_AT_GMIN
    );
    assert_eq!(CYCLE_MEMBERSHIP_AT_GMIN, 0.8);
    assert_eq!(cycle_length_membership(150.0, 55.0, 150.0), 1.0);
    // halfway up the lower ramp, and halfway from GMIN to GMAX
    assert_close(cycle_length_membership(46.75, 55.0, 150.0), 0.4);
    assert_close(cycle_length_membership(102.5, 55.0, 150.0), 0.9);
}

// koppen membership

#[test]
fn degrades_on_a_mismatch_and_never_zeroes() {
    let allowed = codes(&["Cfa", "Dfa"]);
    assert_eq!(koppen_membership("Cfa", &allowed), 1.0);
    assert_close_to(koppen_membership("Csb", &allowed), 0.85, 2);
    assert_close_to(koppen_membership("BWh", &allowed), 0.7, 2);
    assert_eq!(koppen_membership("BWh", &[]), 1.0);
}

/// The brief's three readings, exactly: the code itself, its main class, and neither
#[test]
fn koppen_reads_its_own_code_its_main_class_and_a_mismatch() {
    let allowed = codes(&["Cfa", "Dfa"]);
    assert_eq!(koppen_membership("Dfa", &allowed), 1.0);
    assert_eq!(koppen_membership("Dfb", &allowed), 0.85);
    assert_eq!(koppen_membership("Aw", &allowed), 0.7);
    // `''.slice(0, 1)` is empty, and every code starts with it
    assert_eq!(koppen_membership("", &allowed), 0.85);
}

// ecocrop membership

#[test]
fn is_the_minimum_across_parameters() {
    let score = ecocrop_membership(
        &envelope(),
        &EcocropObservation {
            mean_temp_c: 10.0,
            ..observation()
        },
        false,
    );
    let values = ECOCROP_PARAMETERS.map(|parameter| score.by_parameter.at(parameter));
    let minimum = values
        .iter()
        .fold(f64::INFINITY, |minimum, &value| minimum.min(value));
    assert_close_to(score.overall, minimum, 2);
}

#[test]
fn names_the_limiting_parameter_as_the_argmin() {
    let score = ecocrop_membership(
        &envelope(),
        &EcocropObservation {
            mean_temp_c: 9.0,
            ..observation()
        },
        false,
    );
    assert_eq!(score.limiting_parameter, EcocropParameter::Temperature);
    assert_close_to(score.by_parameter.temperature, score.overall, 2);
}

#[test]
fn disables_the_rainfall_trapezoid_when_the_bed_is_irrigated() {
    let dry = EcocropObservation {
        annual_rainfall_mm: 100.0,
        ..observation()
    };
    assert_eq!(
        ecocrop_membership(&envelope(), &dry, false)
            .by_parameter
            .rainfall,
        0.0
    );
    assert_eq!(
        ecocrop_membership(&envelope(), &dry, true)
            .by_parameter
            .rainfall,
        1.0
    );
    assert_eq!(
        ecocrop_membership(&envelope(), &dry, false).limiting_parameter,
        EcocropParameter::Rainfall
    );
}

#[test]
fn stays_inside_the_unit_interval_for_every_parameter() {
    let score = ecocrop_membership(&envelope(), &observation(), false);
    for parameter in ECOCROP_PARAMETERS {
        let value = score.by_parameter.at(parameter);
        assert!((0.0..=1.0).contains(&value), "{parameter:?} reads {value}");
    }
}

// climate-gate.test.ts: the temperatures a crop actually stands in

#[test]
fn rules_a_cool_season_perennial_out_of_a_desert_bed_on_the_summer_it_cant_leave() {
    let phoenix = hot_desert_site_fixture();
    let ramps = need("ramps");
    // the diagnosis: ramps' window is months 3 to 5, which at Phoenix averages a benign 23 C,
    // while the 35 C July it sits through as a dormant bulb is the month that decides the matter
    assert_close_to(growing_season_mean_temp_c(ramps, &phoenix), 23.0, 0);
    assert!(ramps.envelope.temperature_c.absolute_max < hottest(&phoenix));

    let outcome = climate_gate(ramps, &phoenix, P20);
    assert!(!outcome.passed);
    assert_eq!(cause_of(&outcome.limiting), Some(&ecocrop_temperature()));
    assert_eq!(climate_fit(ramps, &phoenix, P20, true), 0.0);
}

#[test]
fn still_admits_the_crops_a_desert_bed_genuinely_suits() {
    let phoenix = hot_desert_site_fixture();
    // the last two are perennials, and they're the point: a desert bed keeps the perennials whose
    // own envelope reaches a desert July, so this is a hot limb
    for id in ["okra", "cowpea", "sorghum-sudangrass", "rosemary", "fig"] {
        assert!(climate_gate(need(id), &phoenix, P20).passed, "{id}");
    }
}

/// Thyme, oregano, sage, winter savory and hyssop are Mediterranean-basin sub-shrubs, the same
/// family as rosemary and from the same region. They borrow the subtropical hot limb in `rows.ts`
/// and nothing else, and this pins both ends of that: the herbs are admitted at Phoenix, the
/// temperate perennials the hot limb exists to catch are still refused there on the same July, and
/// the herbs keep the temperate cold end, so a cold garden reads them as it reads tarragon
#[test]
fn admits_the_mediterranean_herbs_at_phoenix_without_letting_the_woodland_perennials_back_in() {
    let phoenix = hot_desert_site_fixture();
    let home = site_fixture();
    let tarragon = need("tarragon");
    let temperate_floor = tarragon.envelope.temperature_c.absolute_min;
    let subtropical_ceiling = need("rosemary").envelope.temperature_c.absolute_max;
    for id in ["thyme", "oregano", "sage", "winter-savory", "hyssop"] {
        let herb = need(id);
        assert!(is_perennial(herb), "{id}");
        assert_eq!(
            herb.envelope.temperature_c.absolute_max, subtropical_ceiling,
            "{id}"
        );
        assert_eq!(
            herb.envelope.temperature_c.absolute_min, temperate_floor,
            "{id}"
        );
        assert!(climate_gate(herb, &phoenix, P20).passed, "{id}");
        assert!(climate_fit(herb, &phoenix, P20, true) > 0.0, "{id}");
        assert!(climate_gate(herb, &home, P20).passed, "{id}");
        assert_eq!(
            climate_fit(herb, &home, P20, true),
            climate_fit(tarragon, &home, P20, true),
            "{id}"
        );
    }
    // the first three are woodland and heath perennials, the last three the temperate crops
    // deliberately left on `hardy-perennial`: being ruled out of a Phoenix summer is the right
    // answer for a hop bine and a horseradish root
    for id in [
        "ramps",
        "wild-ginger",
        "teaberry",
        "hops",
        "horseradish",
        "jerusalem-artichoke",
    ] {
        let outcome = climate_gate(need(id), &phoenix, P20);
        assert!(!outcome.passed, "{id}");
        assert_eq!(
            cause_of(&outcome.limiting),
            Some(&ecocrop_temperature()),
            "{id}"
        );
        assert_eq!(climate_fit(need(id), &phoenix, P20, true), 0.0, "{id}");
    }
}

/// The limb deliberately not added. A dormant apple survives a month whose mean sits below its
/// ECOCROP floor, which is why winter is hardiness' job. Reading the coldest month here as well
/// would refuse every temperate perennial its own home
#[test]
fn never_judges_a_perennial_on_the_winter_it_sleeps_through() {
    let home = site_fixture();
    let apple = need("apple");
    assert!(coldest(&home) < apple.envelope.temperature_c.absolute_min);
    assert!(climate_gate(apple, &home, P20).passed);
    assert!(climate_fit(apple, &home, P20, true) > 0.0);
}

#[test]
fn leaves_a_temperate_perennial_alone_where_its_summer_is_inside_the_envelope() {
    let home = site_fixture();
    for crop in catalog().iter().filter(|crop| is_perennial(crop)) {
        if crop.envelope.temperature_c.absolute_max > hottest(&home) {
            assert_ne!(
                cause_of(&climate_gate(crop, &home, P20).limiting),
                Some(&ecocrop_temperature()),
                "{}",
                crop.id
            );
        }
    }
}

#[test]
fn judges_every_annual_on_its_growing_window_alone_exactly_as_before() {
    for site in [site_fixture(), hot_desert_site_fixture()] {
        for crop in catalog()
            .iter()
            .filter(|candidate| !is_perennial(candidate))
        {
            let window_only = ecocrop_membership(
                &crop.envelope,
                &EcocropObservation {
                    mean_temp_c: growing_season_mean_temp_c(crop, &site),
                    annual_rainfall_mm: site
                        .normals
                        .monthly_precip_mm
                        .iter()
                        .fold(0.0, |total, month| total + month),
                    season_length_days: season_length_days(&site, P20),
                    koppen_code: site.koppen_code.clone(),
                },
                true,
            );
            assert_eq!(
                climate_fit(crop, &site, P20, true),
                window_only.overall,
                "{} at {}",
                crop.id,
                site.label
            );
        }
    }
}

// a plant recorded wild only where winters are cold

/// Nairobi, as the site model reads it: Cfb, no frost, every month between 15 and 20 C. Inside the
/// cool-perennial envelope in every month, so on temperature alone ramps, western wild ginger and
/// eastern teaberry would head a shaded bed there
fn highland_tropics() -> Site {
    let mut site = site_fixture();
    site.koppen_code = "Cfb".to_owned();
    site.hardiness = vec![HardinessRating::Usda2023 {
        extreme_min_temp_c: 5.0,
        zone_label: "11b".to_owned(),
        basis: None,
    }];
    site.normals.monthly_mean_temp_c = vec![
        19.0, 20.0, 20.0, 19.0, 18.0, 16.0, 15.0, 15.0, 17.0, 18.0, 18.0, 18.0,
    ];
    site
}

#[test]
fn is_refused_a_winter_that_never_reaches_the_chilling_band_and_told_why() {
    for site in [highland_tropics(), frost_free_site_fixture(json!({}))] {
        for id in ["ramps", "wild-ginger", "teaberry"] {
            let crop = need(id);
            assert!(crop.cold_winter_only, "{id}");
            let outcome = cold_winter_gate(crop, &site);
            assert!(!outcome.passed, "{id} at {}", site.label);
            assert_eq!(
                cause_of(&outcome.limiting),
                Some(&LimitingFactorKind::ColdWinter),
                "{id}"
            );
            assert!(
                explanation_of(&outcome.limiting).contains(&format!("{CHILL_CEILING_C} C")),
                "{id}"
            );
        }
    }
    // the highland is inside the envelope in every month, so the winter is the reason given. At
    // Pune the envelope refuses the 30 C summer first, and that is the reason a gardener reads
    // there
    for id in ["ramps", "wild-ginger", "teaberry"] {
        assert_eq!(
            cause_of(&climate_gate(need(id), &highland_tropics(), P20).limiting),
            Some(&LimitingFactorKind::ColdWinter),
            "{id}"
        );
    }
}

#[test]
fn keeps_its_own_home_where_the_coldest_month_sits_under_the_band() {
    let home = site_fixture();
    assert!(coldest(&home) <= CHILL_CEILING_C);
    for id in ["ramps", "wild-ginger", "teaberry"] {
        assert!(cold_winter_gate(need(id), &home).passed, "{id}");
    }
}

#[test]
fn asks_nothing_of_a_crop_that_doesnt_carry_the_flag_whatever_the_winter() {
    let mut flagged: Vec<&str> = catalog()
        .iter()
        .filter(|crop| crop.cold_winter_only)
        .map(|crop| crop.id.as_str())
        .collect();
    flagged.sort_unstable();
    assert_eq!(flagged, ["ramps", "teaberry", "wild-ginger"]);
    let highland = highland_tropics();
    for crop in catalog() {
        if !crop.cold_winter_only {
            assert!(cold_winter_gate(crop, &highland).passed, "{}", crop.id);
        }
    }
}

// olive is gated on its catalog chill figure. Olive carries the catalog's 150-hour chill figure
// (De Melo-Abreu et al. 2004, Sahli et al. 2012). Pune never reaches it and Phoenix's 180 clears
// it

#[test]
fn is_refused_where_the_site_accumulates_no_chill_and_passes_where_it_clears_150_hours() {
    let olive = need("olive");
    assert!(!chill_gate(olive, &frost_free_site_fixture(json!({}))).passed);
    assert!(chill_gate(olive, &hot_desert_site_fixture()).passed);
}

// a short-day crop needs its days to a harvest before the first fall freeze. By
// `dayLengthHours`, days at 42.37 N first run shorter than 12.75 hours on day 251 (Sep 8), and at
// 42.37 S on day 65 (Mar 6). The fixture site's first fall freeze at the 50 percent level is day
// 295 (Oct 22), 123 days after June 21 and 44 after the days shorten, against the 70.5 days winged
// bean needs from there to a first pod

/// `withTrigger(crop, change)`: the crop with its day-length figures changed
fn with_trigger(crop: &Crop, change: impl FnOnce(&mut PhotoperiodTrigger)) -> Crop {
    let mut changed = crop.clone();
    change(
        changed
            .photoperiod
            .as_mut()
            .unwrap_or_else(|| panic!("{} carries no day-length figures", crop.id)),
    );
    changed
}

fn winged_bean_trigger() -> PhotoperiodTrigger {
    need("winged-bean")
        .photoperiod
        .clone()
        .expect("winged bean carries day-length figures")
}

/// The fixture's frost dates moved half a year on, for a site in the southern hemisphere: the last
/// spring freeze falls near day 300 and the first fall freeze near day 110. The frost-free days
/// stay the northern curve's own, since moving every date together leaves each span as it was
fn southern_frost() -> FrostExceedanceCurve {
    let north = site_fixture().frost[0];
    FrostExceedanceCurve {
        last_spring_freeze: by_percentile([312.0, 307.0, 302.0, 297.0, 292.0]),
        first_fall_freeze: by_percentile([92.0, 97.0, 102.0, 107.0, 112.0]),
        ..north
    }
}

#[test]
fn refuses_winged_bean_at_the_fixture_site_where_the_days_shorten_too_late() {
    let outcome = photoperiod_gate(need("winged-bean"), &site_fixture(), P50);
    assert!(!outcome.passed);
    let factor = outcome
        .limiting
        .as_ref()
        .expect("a refusal carries its factor");
    assert_eq!(factor.stage, PipelineStage::ClimateGate);
    assert_eq!(factor.cause, photoperiod(PhotoperiodRefusal::Frost));
    assert!(factor.explanation.contains("Sep 8"));
    assert_close_to(factor.membership, 44.0 / 70.5, 6);
}

#[test]
fn keeps_winged_bean_at_a_frost_free_site_in_south_florida() {
    let bean = need("winged-bean");
    let miami = location(25.76, -80.19);
    assert!(photoperiod_gate(bean, &frost_free_site_fixture(miami.clone()), P50).passed);
    // under the fixture's frost dates the same days are refused, so it's the frost-free record
    // that keeps the crop
    assert!(!photoperiod_gate(bean, &site_with(&[miami]), P50).passed);
}

#[test]
fn counts_from_december_21_at_a_southern_site_where_the_days_shorten_on_mar_6() {
    let mut site = site_with(&[location(-42.37, -71.11)]);
    site.frost = vec![southern_frost()];
    let outcome = photoperiod_gate(need("winged-bean"), &site, P50);
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&photoperiod(PhotoperiodRefusal::Frost))
    );
    assert!(explanation_of(&outcome.limiting).contains("Mar 6"));
}

#[test]
fn passes_a_harvest_that_lands_on_the_freeze_day_and_refuses_one_a_day_later() {
    let bean = need("winged-bean");
    let home = site_fixture();
    let harvest_in = |to_harvest_days: f64| {
        let crop = with_trigger(bean, |trigger| trigger.to_harvest_days = to_harvest_days);
        photoperiod_gate(&crop, &home, P50).passed
    };
    assert!(harvest_in(44.0));
    assert!(!harvest_in(45.0));
}

#[test]
fn asks_nothing_of_a_crop_with_no_day_length_figures_and_only_winged_bean_has_them() {
    let tomato = need("tomato");
    assert!(tomato.photoperiod.is_none());
    assert!(photoperiod_gate(tomato, &site_fixture(), P50).passed);
    let gated: Vec<&str> = catalog()
        .iter()
        .filter(|crop| crop.photoperiod.is_some())
        .map(|crop| crop.id.as_str())
        .collect();
    assert_eq!(gated, ["winged-bean"]);
}

#[test]
fn refuses_a_critical_length_the_year_never_reaches_and_says_what_the_days_are_for() {
    let bean = need("winged-bean");
    // days at 5 N run between about 11.7 and 12.3 hours, so none is shorter than 10
    let tropics = site_with(&[location(5.0, -75.0)]);
    let flowers = photoperiod_gate(
        &with_trigger(bean, |trigger| trigger.critical_hours = 10.0),
        &tropics,
        P50,
    );
    assert_eq!(
        explanation_of(&flowers.limiting),
        "Days here never get shorter than 10 hours, which this crop needs to flower"
    );
    let roots = photoperiod_gate(
        &with_trigger(bean, |trigger| {
            trigger.critical_hours = 10.0;
            trigger.triggers = PhotoperiodResponse::StorageOrgan;
        }),
        &tropics,
        P50,
    );
    assert_eq!(
        explanation_of(&roots.limiting),
        "Days here never get shorter than 10 hours, which this crop needs to form the roots or tubers it's grown for"
    );
}

#[test]
fn finds_the_first_day_that_starts_a_run_of_short_days_long_enough_for_a_harvest() {
    let trigger = winged_bean_trigger();
    assert_eq!(short_days_from(&trigger, 42.37, 172.0), Some(251.0));
    assert_eq!(short_days_from(&trigger, -42.37, 355.0), Some(65.0));
    // days at 25.76 N are shorter than 12.75 hours from day 236 (Aug 24) to day 110 (Apr 20),
    // across the new year: 240 days in one run
    assert_eq!(short_days_from(&trigger, 25.76, 172.0), Some(236.0));
    // a start inside the run counts from itself while the run still has 71 days left, the 70.5
    // days to a harvest rounded up: day 40 has 71, day 41 has 70 and waits for August
    assert_eq!(short_days_from(&trigger, 25.76, 300.0), Some(300.0));
    assert_eq!(short_days_from(&trigger, 25.76, 40.0), Some(40.0));
    assert_eq!(short_days_from(&trigger, 25.76, 41.0), Some(236.0));
    // days at 5 N stay under 12.75 hours all year, which is one run that has started
    assert_eq!(short_days_from(&trigger, 5.0, 172.0), Some(172.0));
}

#[test]
fn finds_no_run_where_the_short_days_are_fewer_than_the_days_to_a_harvest() {
    let trigger = winged_bean_trigger();
    let run_of = |to_harvest_days: f64| PhotoperiodTrigger {
        to_harvest_days,
        ..trigger.clone()
    };
    assert_eq!(short_days_from(&run_of(240.0), 25.76, 172.0), Some(236.0));
    assert_eq!(short_days_from(&run_of(241.0), 25.76, 172.0), None);
    let ten_hours = PhotoperiodTrigger {
        critical_hours: 10.0,
        ..trigger.clone()
    };
    assert_eq!(short_days_from(&ten_hours, 5.0, 172.0), None);
}

#[test]
fn refuses_a_site_whose_days_never_stay_short_long_enough_frost_or_not() {
    let bean = need("winged-bean");
    let miami = location(25.76, -80.19);
    let frost_free = frost_free_site_fixture(miami.clone());
    let frosty = site_with(&[miami]);
    // the one run of short days at 25.76 N is 240 days, and this crop needs 300 to a harvest
    let three_hundred = with_trigger(bean, |trigger| trigger.to_harvest_days = 300.0);
    for site in [&frost_free, &frosty] {
        let outcome = photoperiod_gate(&three_hundred, site, P50);
        assert!(!outcome.passed, "{}", site.label);
        let factor = outcome
            .limiting
            .as_ref()
            .expect("a refusal carries its factor");
        assert_eq!(factor.cause, photoperiod(PhotoperiodRefusal::Latitude));
        assert_eq!(factor.membership, 0.0);
        assert_eq!(
            factor.explanation,
            "Days here never stay shorter than 12.75 hours long enough for this crop to flower"
        );
    }
    // a harvest the run holds is no reason to refuse a frost-free site, as before
    let two_hundred_forty = with_trigger(bean, |trigger| trigger.to_harvest_days = 240.0);
    assert!(photoperiod_gate(&two_hundred_forty, &frost_free, P50).passed);
    // and days that never get shorter at all are refused at a frost-free site too
    let tropics = frost_free_site_fixture(location(5.0, -75.0));
    let outcome = photoperiod_gate(
        &with_trigger(bean, |trigger| trigger.critical_hours = 10.0),
        &tropics,
        P50,
    );
    assert_eq!(
        explanation_of(&outcome.limiting),
        "Days here never get shorter than 10 hours, which this crop needs to flower"
    );
}

#[test]
fn is_the_reason_the_whole_climate_gate_gives_at_the_fixture_site_where_nothing_else_refuses() {
    let bean = need("winged-bean");
    let home = site_fixture();
    for outcome in [
        hardiness_gate(bean, &home),
        chill_gate(bean, &home),
        season_gdd_gate(bean, &home, P20),
        ecocrop_gate(bean, &home, P50, true),
        cold_winter_gate(bean, &home),
    ] {
        assert!(outcome.passed, "{outcome:?}");
    }
    assert_eq!(
        cause_of(&climate_gate(bean, &home, P50).limiting),
        Some(&photoperiod(PhotoperiodRefusal::Frost))
    );
}

#[test]
fn leaves_a_site_whose_season_is_too_short_to_the_season_gate_which_comes_first() {
    let short = site_with(&[json!({
        "seasonGdd": season_at_every_level(300, 300),
    })]);
    assert_eq!(
        cause_of(&climate_gate(need("winged-bean"), &short, P50).limiting),
        Some(&LimitingFactorKind::SeasonGdd)
    );
}

/// The season gate reads the degree-days on whichever base sits nearer the crop's own. A base of
/// 7.2 C is as far from 4.4 C as from 10 C in doubles too, and the tie goes to 10 C, as it does in
/// the TypeScript
#[test]
fn the_season_gate_reads_the_degree_days_on_the_base_nearer_the_crops_own() {
    let site = site_with(&[json!({
        "seasonGdd": season_at_every_level(500, 300),
    })]);
    // leaf lettuce counts from 4.4 C and needs 405, winged bean from 12.8 C and needs 1078
    assert_eq!(
        season_gdd_available(need("lettuce-leaf"), &site, P20),
        500.0
    );
    assert!(season_gdd_gate(need("lettuce-leaf"), &site, P20).passed);
    assert_eq!(season_gdd_available(need("winged-bean"), &site, P20), 300.0);
    assert!(!season_gdd_gate(need("winged-bean"), &site, P20).passed);
    let mut halfway = need("tomato").clone();
    halfway
        .thermal
        .as_mut()
        .expect("tomato carries thermal figures")
        .gdd_base_c = 7.2;
    assert_eq!(season_gdd_available(&halfway, &site, P20), 300.0);
    // a crop with no thermal figures reads base 10 C
    assert!(need("apple").thermal.is_none());
    assert_eq!(season_gdd_available(need("apple"), &site, P20), 300.0);
}

/// A need over a warmer base than the supply's is carried to it, by the gap between the two for each
/// day to maturity. Okra's 432 over 12.8 C in 60 days is 600 over 10 C, and sweet corn's 1030 over
/// 6.7 C in 80 is 1214 over 4.4 C. Tomato's 800 over 10 C and leaf lettuce's 405 over 4.4 C are
/// counted as the supply is and stay as they are. The crops carry their figures here, so a change to
/// the catalog leaves these be, and the other base's supply is 0, so reading it would refuse them all
#[test]
fn the_season_gate_carries_a_need_to_the_base_its_supply_is_counted_on() {
    let gate = |[base_c, needed, days]: [f64; 3], [base_4c, base_10c]: [f64; 2]| {
        let mut crop = need("okra").clone();
        let thermal = crop.thermal.as_mut().expect("okra carries thermal figures");
        thermal.gdd_base_c = base_c;
        thermal.gdd_to_maturity = needed;
        thermal.days_to_maturity = days;
        let site = site_with(&[json!({
            "seasonGdd": season_at_every_level(base_4c, base_10c),
        })]);
        season_gdd_gate(&crop, &site, P20)
    };
    let okra = [12.8, 432.0, 60.0];
    // a season short of the 600 and a warmer one
    assert!(!gate(okra, [0.0, 579.0]).passed);
    assert!(gate(okra, [0.0, 620.0]).passed);
    for (crop, carried, counted_over_10c) in [
        (okra, 600.0, true),
        ([10.0, 800.0, 80.0], 800.0, true),
        ([6.7, 1030.0, 80.0], 1214.0, false),
        ([4.4, 405.0, 45.0], 405.0, false),
    ] {
        let season = |supply: f64| {
            if counted_over_10c {
                [0.0, supply]
            } else {
                [supply, 0.0]
            }
        };
        assert!(gate(crop, season(carried)).passed, "{crop:?}");
        assert_factor(
            &gate(crop, season(carried - 1.0)).limiting,
            PipelineStage::ClimateGate,
            LimitingFactorKind::SeasonGdd,
            (carried - 1.0) / carried,
            &format!(
                "The frost-free season at the 20 percent risk level supplies about {} degree-days (each day's warmth above a base temperature, added up), fewer than the {carried} this crop needs to reach maturity",
                carried - 1.0,
            ),
        );
    }
}

/// A crop with a sow window of its own is given the frost-free season's warmth a day for its own
/// days to maturity. Garlic's figures are written out here: 2,430 degree-days over 4.4 C in 270
/// days, which is 9 a day. On NASA POWER's record Amherst's 150 days hold 2,382, which is 15.9 a
/// day, and Bergen's 153 hold 1,332, which is 8.7
#[test]
fn the_season_gate_holds_garlic_to_the_seasons_warmth_a_day() {
    let mut garlic = need("garlic").clone();
    assert!(garlic.sow_window.is_some());
    let thermal = garlic
        .thermal
        .as_mut()
        .expect("garlic carries thermal figures");
    thermal.gdd_base_c = 4.4;
    thermal.gdd_to_maturity = 2430.0;
    thermal.days_to_maturity = 270.0;
    let season = |base_4c: f64, frost_free_days: f64| {
        let mut site = site_with(&[json!({
            "seasonGdd": season_at_every_level(base_4c, 579),
        })]);
        // the days at the 20 percent level, the second of the five, and a whole year at the rest
        site.frost[0].frost_free_days =
            by_percentile([365.0, frost_free_days, 365.0, 365.0, 365.0]);
        site
    };
    assert!(season_gdd_gate(&garlic, &season(2382.0, 150.0), P20).passed);
    // asked at 50, garlic is still read at 20, since the grower's risk moves neither its planting nor
    // its ripening. The whole year of the other levels would leave it short
    assert!(season_gdd_gate(&garlic, &season(2382.0, 150.0), P50).passed);
    assert_factor(
        &season_gdd_gate(&garlic, &season(1332.0, 153.0), P20).limiting,
        PipelineStage::ClimateGate,
        LimitingFactorKind::SeasonGdd,
        1332.0 * (270.0 / 153.0) / 2430.0,
        "The frost-free season at the 20 percent risk level supplies about 1332 degree-days (each day's warmth above a base temperature, added up), fewer than the 2430 this crop needs to reach maturity",
    );
    // a season longer than the crop's 270 days is counted as it is
    assert!(season_gdd_gate(&garlic, &season(2500.0, 300.0), P20).passed);
    // potato grows inside the season, so 60 days at 11 a day leave it short of its 900
    let potato = need("potato");
    assert!(potato.sow_window.is_none());
    assert!(!season_gdd_gate(potato, &season(660.0, 60.0), P20).passed);
}

/// A crop that needs 800 over 10 C, in a season that holds 750 at the 20 percent level and 850 at
/// 50, passes at 50 and is refused at 20, in the gate alone and in the whole climate gate
#[test]
fn the_season_gate_reads_the_season_at_the_growers_own_frost_risk() {
    let mut tomato = need("tomato").clone();
    let thermal = tomato
        .thermal
        .as_mut()
        .expect("tomato carries thermal figures");
    thermal.gdd_base_c = 10.0;
    thermal.gdd_to_maturity = 800.0;
    let mut season = season_at_every_level(2300, 750);
    season["50"] = json!({ "base4C": 2400, "base10C": 850 });
    let site = site_with(&[json!({ "seasonGdd": season })]);
    assert!(season_gdd_gate(&tomato, &site, P50).passed);
    assert_factor(
        &season_gdd_gate(&tomato, &site, P20).limiting,
        PipelineStage::ClimateGate,
        LimitingFactorKind::SeasonGdd,
        750.0 / 800.0,
        "The frost-free season at the 20 percent risk level supplies about 750 degree-days (each day's warmth above a base temperature, added up), fewer than the 800 this crop needs to reach maturity",
    );
    assert!(climate_gate(&tomato, &site, P50).passed);
    assert_eq!(
        cause_of(&climate_gate(&tomato, &site, P20).limiting),
        Some(&LimitingFactorKind::SeasonGdd)
    );
}

/// The brief's two dates, the TypeScript test's own, read as a gardener reads them. At the equator
/// every day is 12 hours, so a critical length under 12 finds no short day at all
#[test]
fn short_days_start_on_sep_8_at_42_n_and_never_at_the_equator_under_12_hours() {
    let trigger = winged_bean_trigger();
    let north = short_days_from(&trigger, 42.37, 172.0).expect("days shorten at 42.37 N");
    assert_eq!((north, day_label(north).as_str()), (251.0, "Sep 8"));
    let south = short_days_from(&trigger, -42.37, 355.0).expect("days shorten at 42.37 S");
    assert_eq!((south, day_label(south).as_str()), (65.0, "Mar 6"));
    for critical_hours in [11.99, 11.0, 10.0] {
        let short = PhotoperiodTrigger {
            critical_hours,
            ..trigger.clone()
        };
        assert_eq!(
            short_days_from(&short, 0.0, 172.0),
            None,
            "{critical_hours} hours"
        );
        let one_day = PhotoperiodTrigger {
            to_harvest_days: 1.0,
            ..short
        };
        assert_eq!(
            short_days_from(&one_day, 0.0, 172.0),
            None,
            "{critical_hours} hours"
        );
    }
}

/// Each climate refusal's sentence, beside the cause and membership it comes with
#[test]
fn each_climate_refusal_says_what_the_typescript_says() {
    let home = site_fixture();
    let pune = frost_free_site_fixture(json!({}));
    let climate = PipelineStage::ClimateGate;

    // fig's -12 C limit against the fixture site's -18 C extreme
    assert_factor(
        &hardiness_gate(need("fig"), &home).limiting,
        climate,
        LimitingFactorKind::Hardiness,
        0.0,
        "The year's lowest temperature here averages -18.0 C, below this crop's -12.0 C cold limit",
    );

    // olive's 150 chilling hours against Pune's none
    assert_factor(
        &chill_gate(need("olive"), &pune).limiting,
        climate,
        LimitingFactorKind::Chill,
        0.0,
        "This site accumulates about 0 chilling hours, fewer than the 150 this crop needs to break dormancy cleanly",
    );
    // the other two metrics, by their own names. A Utah total can be negative, and `Math.round`
    // takes a negative half toward positive infinity, so -2.5 prints as -2
    let with_chill = |metric: ChillMetric, amount: f64| {
        let mut crop = need("apple").clone();
        crop.chill = Some(ChillRequirement { metric, amount });
        crop
    };
    let utah = with_chill(ChillMetric::UtahChillUnits, 800.0);
    assert_factor(
        &chill_gate(&utah, &pune).limiting,
        climate,
        LimitingFactorKind::Chill,
        0.0,
        "This site accumulates about -400 Utah chill units, fewer than the 800 this crop needs to break dormancy cleanly",
    );
    let mut half_unit = pune.clone();
    half_unit.chill.utah_chill_units = -2.5;
    assert!(explanation_of(&chill_gate(&utah, &half_unit).limiting).contains("about -2 Utah"));
    // and a negative zero prints as JavaScript's `String(-0)` does
    half_unit.chill.utah_chill_units = -0.0;
    assert!(explanation_of(&chill_gate(&utah, &half_unit).limiting).contains("about 0 Utah"));
    assert_factor(
        &chill_gate(&with_chill(ChillMetric::DynamicChillPortions, 40.0), &pune).limiting,
        climate,
        LimitingFactorKind::Chill,
        2.0 / 40.0,
        "This site accumulates about 2 chill portions, fewer than the 40 this crop needs to break dormancy cleanly",
    );

    // winged bean's 1078 degree-days over 12.8 C, which its 77 days carry to 1294 over 10 C, against
    // a 300 degree-day season. The gate is asked at 50, and the sentence names that level
    let short = site_with(&[json!({
        "seasonGdd": season_at_every_level(300, 300),
    })]);
    assert_factor(
        &climate_gate(need("winged-bean"), &short, P50).limiting,
        climate,
        LimitingFactorKind::SeasonGdd,
        300.0 / 1294.0,
        "The frost-free season at the 50 percent risk level supplies about 300 degree-days (each day's warmth above a base temperature, added up), fewer than the 1294 this crop needs to reach maturity",
    );

    // winged bean at the fixture site, the frost sentence whole, and a storage organ's, whose verb
    // is what it needs the short days for
    assert_factor(
        &photoperiod_gate(need("winged-bean"), &home, P50).limiting,
        climate,
        photoperiod(PhotoperiodRefusal::Frost),
        44.0 / 70.5,
        "Days here get shorter than 12.75 hours only on Sep 8, and this crop needs about 71 days after that to flower and give a first harvest, past the first fall frost around Oct 22",
    );
    let tuber = with_trigger(need("winged-bean"), |trigger| {
        trigger.triggers = PhotoperiodResponse::StorageOrgan;
    });
    assert_eq!(
        explanation_of(&photoperiod_gate(&tuber, &home, P50).limiting),
        "Days here get shorter than 12.75 hours only on Sep 8, and this crop needs about 71 days after that to form the roots or tubers it's grown for, past the first fall frost around Oct 22"
    );

    // ramps at the highland, whose coldest month is 15 C
    assert_factor(
        &cold_winter_gate(need("ramps"), &highland_tropics()).limiting,
        climate,
        LimitingFactorKind::ColdWinter,
        0.0,
        "The coldest month here averages 15.0 C, above 7.2 C, the warmest an hour can be and still count toward winter chill. This plant is recorded wild only where winters are cold",
    );

    // the envelope, naming the parameter as the union spells it: ramps on a Phoenix July, and
    // olive, whose 365-day cycle the fixture site's 155-day season can't hold
    assert_factor(
        &ecocrop_gate(need("ramps"), &hot_desert_site_fixture(), P20, true).limiting,
        climate,
        ecocrop_temperature(),
        0.0,
        "This site is outside the temperature range ECOCROP gives for this crop (FAO's database of the conditions crops tolerate)",
    );
    assert_factor(
        &ecocrop_gate(need("olive"), &home, P20, true).limiting,
        climate,
        LimitingFactorKind::FaoEcocrop {
            parameter: EcocropParameter::CycleLength,
        },
        0.0,
        "This site is outside the cycle-length range ECOCROP gives for this crop (FAO's database of the conditions crops tolerate)",
    );
}

/// The catalog writes its windows for the north, so a southern site reads each end half a year on,
/// and the growing season's mean temperature follows the mirrored months
#[test]
fn a_southern_site_reads_the_catalog_window_half_a_year_on() {
    let window = |start_month: u32, end_month: u32| GrowingWindow {
        start_month,
        end_month,
    };
    assert_eq!(mirror_growing_window(window(6, 9)), window(12, 3));
    assert_eq!(mirror_growing_window(window(1, 12)), window(7, 6));
    let tomato = need("tomato");
    assert_eq!(growing_window_for(tomato, 42.37), window(5, 9));
    assert_eq!(growing_window_for(tomato, 0.0), window(5, 9));
    assert_eq!(growing_window_for(tomato, -42.37), window(11, 3));
    // November to March at the fixture site's normals: 6, 0, -2, 0 and 5 C
    let south = site_with(&[location(-42.37, -71.11)]);
    assert_close(growing_season_mean_temp_c(tomato, &south), 9.0 / 5.0);
}

// light-gate.test.ts: lightGate reads only the months a crop could be in the ground at this site

const PERCENTILE: ExceedancePercentile = ExceedancePercentile::P20;

/// A frost curve that reads the same at every percentile a fixture asks for, so a test can hold the
/// shape of the season fixed while it varies `frost_offset_days` or the percentile alone
fn frost_curve(last_spring_freeze: f64, first_fall_freeze: f64) -> FrostExceedanceCurve {
    FrostExceedanceCurve {
        threshold_c: 0.0,
        last_spring_freeze: every(last_spring_freeze),
        first_fall_freeze: every(first_fall_freeze),
        frost_free_days: every(first_fall_freeze - last_spring_freeze),
        frost_free: every(false),
        frost_years: 30,
    }
}

fn site_with_frost(curve: FrostExceedanceCurve) -> Site {
    let mut site = site_fixture();
    site.frost = vec![curve];
    site
}

/// Tromso's own frost-free season: May 29 (day 149) to September 27 (day 270)
fn tromso() -> Site {
    site_with_frost(frost_curve(149.0, 270.0))
}

/// A last spring freeze falling inside April, so April is partly in season here and nowhere near it
/// at Tromso
fn early_spring_site() -> Site {
    site_with_frost(frost_curve(100.0, 270.0))
}

// April through October: dark at both ends, bright May to September. Tromso's own season keeps
// only the bright months, so a crop with this window and this bed passes there and nowhere the
// dark ends are in season
const APRIL_TO_OCTOBER_DLI: [f64; 12] = [
    10.0, 10.0, 10.0, 10.0, 30.0, 30.0, 30.0, 30.0, 30.0, 10.0, 10.0, 10.0,
];

/// `{ ...cited, value }`: the same record holding another value
fn set_value(cited: &mut Cited<f64>, to: f64) {
    match cited {
        Cited::Verbatim { value, .. }
        | Cited::Derived { value, .. }
        | Cited::Inferred { value, .. }
        | Cited::Computed { value, .. }
        | Cited::Unsourced { value, .. } => *value = to,
    }
}

/// `seasonalCrop(base, frostOffsetDays)`: the crop on an April-to-October window with a floor of 20
/// and no disorder ceiling
fn seasonal_crop(base: &Crop, frost_offset_days: f64) -> Crop {
    let mut crop = base.clone();
    crop.window = GrowingWindow {
        start_month: 4,
        end_month: 10,
    };
    crop.frost_offset_days = frost_offset_days;
    set_value(&mut crop.light.dli_min_mol_m2_day, 20.0);
    crop.light.dli_max_before_disorder_mol_m2_day = None;
    crop
}

#[test]
fn skips_a_catalog_month_wholly_outside_the_site_season_and_passes_on_what_is_left() {
    let crop = seasonal_crop(need("lettuce-leaf"), 0.0);
    let bed = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    let outcome = light_gate(&crop, &bed, &tromso(), PERCENTILE);
    assert!(outcome.passed);
    // the catalog window is untouched even though April and October dropped out of the check
    assert_eq!(
        outcome.light.window,
        GrowingWindow {
            start_month: 4,
            end_month: 10
        }
    );
    // May to September are all the same 30: any other mean would mean April or October leaked in
    assert_close_to(outcome.light.mean_dli_mol_m2_day, 30.0, 5);
}

#[test]
fn still_refuses_the_same_crop_where_the_dark_month_falls_inside_the_season() {
    let crop = seasonal_crop(need("lettuce-leaf"), 0.0);
    let bed = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    let outcome = light_gate(&crop, &bed, &early_spring_site(), PERCENTILE);
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 4 })
    );
}

#[test]
fn skips_nothing_at_a_frost_free_site() {
    let crop = seasonal_crop(need("lettuce-leaf"), 0.0);
    let bed = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    let outcome = light_gate(&crop, &bed, &frost_free_site_fixture(json!({})), PERCENTILE);
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 4 })
    );
}

#[test]
fn keeps_the_month_a_hardy_crop_is_sown_into_early_ahead_of_the_last_frost() {
    // -30: sown a month before the last spring freeze, which at Tromso pulls the season's own
    // start back from day 149 (in May) to day 119 (in April)
    let crop = seasonal_crop(need("lettuce-leaf"), -30.0);
    let bed = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    let outcome = light_gate(&crop, &bed, &tromso(), PERCENTILE);
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 4 })
    );
}

// lightGate refuses wild ginger past its own survival ceiling

#[test]
fn refuses_a_bed_whose_season_mean_is_at_or_above_36_4_mol_m2_d_and_admits_one_in_light_shade_below_it(
) {
    let crop = need("wild-ginger");

    // 40 clears the 36.4 figure comfortably: a season mean built from a weighted average of
    // several months lands a hair off an exact float literal, so the fixture sits well clear of
    // the boundary
    let bright = bed_light_fixture("bed-bright", 0.0, [40.0; 12]);
    let refused = light_gate(crop, &bright, &site_fixture(), PERCENTILE);
    assert!(!refused.passed);
    assert_eq!(
        cause_of(&refused.limiting),
        Some(&LimitingFactorKind::DliSurvivalCeiling)
    );

    let dim = bed_light_fixture("bed-dim", 0.3, [30.0; 12]);
    let admitted = light_gate(crop, &dim, &site_fixture(), PERCENTILE);
    assert!(admitted.passed);
}

// lightGate holds the design ceiling to the bake alone. Light well above every minimum in every
// month, so the shade ceiling is the only question
const BRIGHT: [f64; 12] = [40.0; 12];

#[test]
fn admits_a_bed_the_bake_leaves_unshaded_where_the_surroundings_take_three_tenths_of_the_light() {
    let tomato = need("tomato");
    assert_eq!(*tomato.light.max_design_rsr.value(), 0.2);

    let open = bed_light_fixture("bed-open", 0.0, BRIGHT);
    let outcome = light_gate(
        tomato,
        &shaded_by_surroundings(&open, PARTLY_SHELTERED),
        &site_fixture(),
        PERCENTILE,
    );
    assert!(outcome.passed);
    // the total still carries the surroundings, which is what the yield curve is read on
    assert_close_to(outcome.light.cumulative_rsr, 0.3, 6);
    assert_close_to(outcome.light.baked_rsr, 0.0, 9);
}

#[test]
fn refuses_a_bed_the_bake_shades_past_the_ceiling_under_every_answer_to_what_surrounds_it() {
    let tomato = need("tomato");
    let panel_shaded = bed_light_fixture("bed-panels", 0.25, BRIGHT);
    for (exposure, share) in [("open", OPEN), ("partly-sheltered", PARTLY_SHELTERED)] {
        let outcome = light_gate(
            tomato,
            &shaded_by_surroundings(&panel_shaded, share),
            &site_fixture(),
            PERCENTILE,
        );
        assert!(!outcome.passed, "{exposure}");
        assert_eq!(
            cause_of(&outcome.limiting),
            Some(&LimitingFactorKind::MaxDesignRsr),
            "{exposure}"
        );
        assert_close_to(outcome.light.baked_rsr, 0.25, 6);
    }
}

#[test]
fn names_the_percentage_the_bake_takes_with_the_surroundings_left_out_of_it() {
    let tomato = need("tomato");
    let panel_shaded = bed_light_fixture("bed-panels", 0.25, BRIGHT);
    let outcome = light_gate(
        tomato,
        &shaded_by_surroundings(&panel_shaded, PARTLY_SHELTERED),
        &site_fixture(),
        PERCENTILE,
    );
    // the total is 1 - 0.75 x 0.7, about 48 percent, and the sentence says 25
    assert_close_to(outcome.light.cumulative_rsr, 0.475, 6);
    assert_eq!(
        explanation_of(&outcome.limiting),
        "Panels and anything drawn take 25 percent of the light at this crop's height over the season, above the 20 percent limit set for this kind of crop"
    );
    assert_close_to(membership_of(&outcome.limiting), 0.8, 6);
}

/// The season's two edges. A month whose first day is the first fall freeze is in season, because
/// the test is a forward distance of at most the season's span. A window the season leaves no
/// month of is read whole
#[test]
fn the_season_keeps_a_month_that_starts_on_the_freeze_and_reads_an_emptied_window_whole() {
    let crop = seasonal_crop(need("lettuce-leaf"), 0.0);
    let bed = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    // Tromso's spring with the first fall freeze on October 1, day 274: October's 10 now counts
    let october_freeze = site_with_frost(frost_curve(149.0, 274.0));
    assert_eq!(
        cause_of(&light_gate(&crop, &bed, &october_freeze, PERCENTILE).limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 10 })
    );
    // December to February at the fixture site, whose season runs from day 125 to day 280 at this
    // risk, so none of the three is in season and all three are read
    let mut winter = crop.clone();
    winter.window = GrowingWindow {
        start_month: 12,
        end_month: 2,
    };
    let light = season_light_for(&winter, &bed, &site_fixture(), PERCENTILE);
    assert_eq!(light.mean_dli_mol_m2_day, 10.0);
    assert_eq!(
        cause_of(&light_gate(&winter, &bed, &site_fixture(), PERCENTILE).limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 12 })
    );
}

/// `bedLightFixture('bed-a', 0.72)` as built here is the file the testkit wrote, bit for bit, so
/// every bed light above is the testkit's own
#[test]
fn the_bed_light_builder_is_the_testkits_own() {
    let written: BedLight = serde_json::from_str(BED_LIGHT).expect("bed-light.json reads");
    assert_eq!(
        bed_light_fixture("bed-a", 0.72, open_sky_dli(36.0)),
        written
    );
}

/// `season-light.json` is the TypeScript's `seasonLightFor` for ramps in that bed at the fixture
/// site, so the port gives back the same numbers to the last bit. Ramps are sown 28 days before
/// the day-125 freeze, so their season runs from day 97 to day 280, March lies wholly outside it,
/// and April and May are what's averaged
#[test]
fn the_season_light_is_the_typescripts_to_the_last_bit() {
    let written: SeasonLight = serde_json::from_str(SEASON_LIGHT).expect("season-light.json reads");
    let light: BedLight = serde_json::from_str(BED_LIGHT).expect("bed-light.json reads");
    assert_eq!(
        season_light_for(need("ramps"), &light, &site_fixture(), PERCENTILE),
        written
    );
}

/// The floor, the survival ceiling and the disorder advisory, each with its sentence
#[test]
fn each_light_finding_says_what_the_typescript_says() {
    let light = PipelineStage::LightGate;

    // April's 10 under the seasonal lettuce's floor of 20, at the early-spring site
    let crop = seasonal_crop(need("lettuce-leaf"), 0.0);
    let dark = bed_light_fixture("bed-a", 0.0, APRIL_TO_OCTOBER_DLI);
    assert_factor(
        &light_gate(&crop, &dark, &early_spring_site(), PERCENTILE).limiting,
        light,
        LimitingFactorKind::DliMinimum { month: 4 },
        0.5,
        "Only 10.0 mol/m²/d reaches this crop's height in April, and the crop needs at least 20.0",
    );

    // wild ginger's survival ceiling of 36.4 against a season mean of 40
    let bright = bed_light_fixture("bed-bright", 0.0, BRIGHT);
    assert_factor(
        &light_gate(need("wild-ginger"), &bright, &site_fixture(), PERCENTILE).limiting,
        light,
        LimitingFactorKind::DliSurvivalCeiling,
        36.4 / 40.0,
        "The light at this crop's height averages 40.0 mol/m²/d over the season, at or above the 36.4 at which a field study saw this plant's survival fall",
    );

    // leaf lettuce, whose disorder ceiling is 17, in a bed reading 20 every month. Its season
    // starts on day 111, so March drops out and April is the first month above the ceiling. It
    // passes, and the advisory carries the fit
    let lettuce = need("lettuce-leaf");
    let twenty = bed_light_fixture("bed-a", 0.0, [20.0; 12]);
    let outcome = light_gate(lettuce, &twenty, &site_fixture(), PERCENTILE);
    assert!(outcome.passed);
    let fit = dli_fit(
        &outcome.light,
        *lettuce.light.dli_min_mol_m2_day.value(),
        *lettuce.light.dli_target_mol_m2_day.value(),
        Some(17.0),
    );
    assert_eq!(outcome.fit, fit);
    assert_close(fit, 1.0 - 3.0 / 17.0);
    assert_eq!(outcome.light.days_above_disorder_ceiling, 30 + 31 + 30);
    assert_factor(
        &outcome.limiting,
        light,
        LimitingFactorKind::DliDisorderCeiling { month: 4 },
        fit,
        "The light at this crop's height averages above 17 mol/m²/d for a whole month, where greenhouse trials saw tipburn in lettuce. Outdoors the cultivar and the airflow matter more than the number, so treat it as a reason to pick a variety that resists tipburn or to sow earlier",
    );
}

/// Each line is drawn where the TypeScript draws it. A coldest month at exactly 7.2 C is cold
/// enough, a month exactly at the disorder ceiling isn't above it, and a season mean exactly at the
/// survival ceiling is refused. The advisory names the first month above the ceiling, which
/// needn't be the window's first
#[test]
fn each_line_is_drawn_where_the_typescript_draws_it() {
    let mut edge = highland_tropics();
    edge.normals.monthly_mean_temp_c[6] = CHILL_CEILING_C;
    assert!(cold_winter_gate(need("ramps"), &edge).passed);

    // leaf lettuce's season at the fixture site is April to June, and its disorder ceiling is 17
    let lettuce = need("lettuce-leaf");
    let at_ceiling = bed_light_fixture("bed-a", 0.0, [17.0; 12]);
    let outcome = light_gate(lettuce, &at_ceiling, &site_fixture(), PERCENTILE);
    assert_eq!(outcome.light.days_above_disorder_ceiling, 0);
    assert_eq!((outcome.passed, outcome.limiting), (true, None));
    let mut dim_april = [20.0; 12];
    dim_april[3] = 16.0;
    let outcome = light_gate(
        lettuce,
        &bed_light_fixture("bed-a", 0.0, dim_april),
        &site_fixture(),
        PERCENTILE,
    );
    assert!(outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::DliDisorderCeiling { month: 5 })
    );

    // wild ginger, its survival ceiling moved to the season mean its bed reads
    let mut ginger = need("wild-ginger").clone();
    let bright = bed_light_fixture("bed-bright", 0.0, BRIGHT);
    let mean = season_light_for(&ginger, &bright, &site_fixture(), PERCENTILE).mean_dli_mol_m2_day;
    set_value(
        ginger
            .light
            .dli_max_before_survival_loss_mol_m2_day
            .as_mut()
            .expect("wild ginger carries a survival ceiling"),
        mean,
    );
    assert_eq!(
        cause_of(&light_gate(&ginger, &bright, &site_fixture(), PERCENTILE).limiting),
        Some(&LimitingFactorKind::DliSurvivalCeiling)
    );
}

/// The fit climbs from the floor to the target and, past the disorder ceiling, gives up the share
/// it overshoots by, at most half
#[test]
fn the_light_fit_climbs_to_its_target_and_gives_ground_past_the_disorder_ceiling() {
    let written: SeasonLight = serde_json::from_str(SEASON_LIGHT).expect("season-light.json reads");
    let at = |mean_dli_mol_m2_day: f64| SeasonLight {
        mean_dli_mol_m2_day,
        ..written.clone()
    };
    assert_eq!(dli_fit(&at(4.0), 5.0, 15.0, None), 0.0);
    // exactly at the floor: admitted, at the bottom of its band
    assert_eq!(dli_fit(&at(5.0), 5.0, 15.0, None), 0.0);
    assert_eq!(dli_fit(&at(10.0), 5.0, 15.0, None), 0.5);
    assert_eq!(dli_fit(&at(20.0), 5.0, 15.0, None), 1.0);
    assert_close(dli_fit(&at(22.0), 5.0, 15.0, Some(20.0)), 0.9);
    assert_eq!(dli_fit(&at(40.0), 5.0, 15.0, Some(20.0)), 0.5);
    // a target at the floor leaves nothing to climb
    assert_eq!(dli_fit(&at(5.0), 5.0, 5.0, None), 1.0);
}

/// The bonus needs a crop that benefits, a site past the water-limitation threshold, 30 heat days
/// or more and shade in the bed, and then it's the product of the three terms and 0.15
#[test]
fn the_shade_benefit_bonus_grows_with_heat_water_and_shade() {
    let phoenix = hot_desert_site_fixture();
    let ramps = need("ramps");
    assert!(ramps.light.shade_benefiting_when_water_limited);
    let shaded = season_light_for(
        ramps,
        &bed_light_fixture("bed-a", 0.3, BRIGHT),
        &phoenix,
        PERCENTILE,
    );
    // Phoenix's index of 0.9 sits 0.55 up the ramp from the 0.35 threshold to 1, and its 167 heat
    // days fill the heat term
    let water = (0.9 - 0.35) / (1.0 - 0.35);
    let full = water * shaded.cumulative_rsr * MAX_SHADE_BENEFIT_BONUS;
    assert_close(shade_benefit_bonus(ramps, &phoenix, &shaded), full);
    let mut warm = phoenix.clone();
    warm.heat_days_above_30c = 60.0;
    assert_close(shade_benefit_bonus(ramps, &warm, &shaded), full / 2.0);
    // the gate hands back the same figure
    let outcome: LightGateOutcome = light_gate(
        ramps,
        &bed_light_fixture("bed-a", 0.3, BRIGHT),
        &phoenix,
        PERCENTILE,
    );
    assert_eq!(
        outcome.shade_benefit_bonus,
        shade_benefit_bonus(ramps, &phoenix, &shaded)
    );

    // each missing condition leaves nothing
    assert!(!need("okra").light.shade_benefiting_when_water_limited);
    assert_eq!(shade_benefit_bonus(need("okra"), &phoenix, &shaded), 0.0);
    assert_eq!(shade_benefit_bonus(ramps, &site_fixture(), &shaded), 0.0);
    let mut mild = phoenix.clone();
    mild.heat_days_above_30c = 29.0;
    assert_eq!(shade_benefit_bonus(ramps, &mild, &shaded), 0.0);
    let open = season_light_for(
        ramps,
        &bed_light_fixture("bed-a", 0.0, BRIGHT),
        &phoenix,
        PERCENTILE,
    );
    assert_eq!(shade_benefit_bonus(ramps, &phoenix, &open), 0.0);
}

#[test]
fn the_shade_benefit_bonus_is_declared_unsourced_with_its_three_figures() {
    assert_eq!(
        serde_json::to_value(shade_benefit_bonus_claim()).expect("the claim writes"),
        json!({
            "provenance": "unsourced",
            "value": { "maxBonus": 0.15, "heatDayThreshold": 30, "heatDaySaturation": 90 },
            "tier": null,
            "citations": [],
            "justification": "The shade-benefit bonus (at most 0.15 of the light score, rising as heat days above 30 C go from 30 to 90) is a design choice of this app. Studies report where a shade benefit appears, and no cited study sets its size for a given count of heat days",
            "caveat": null,
        })
    );
}

// a crop reads a bed's light at its own height, off the planes above the ground

/// A shrub `height_m` tall, which is read at its whole height
fn crop_of_height(height_m: f64) -> Crop {
    let mut crop = need("blueberry").clone();
    assert_eq!(crop.life_cycle, LifeCycle::WoodyPerennial);
    crop.footprint.height_m.typical_m = height_m;
    crop
}

/// A bed under `BRIGHT`'s open sky whose soil stands `raised_height_m` high, reading `ground`
/// mol/m²/d every month at the ground and, on the plane at each `(height_m, mean)`, that mean,
/// with a baked mean one higher, so the two are seen to be read each from its own
fn raised_light(raised_height_m: f64, ground: f64, planes: &[(f64, f64)]) -> BedLight {
    BedLight {
        raised_height_m,
        monthly_mean_dli_mol_m2_day: [ground; 12],
        monthly_baked_mean_dli_mol_m2_day: [ground; 12],
        monthly_rsr: [1.0 - ground / 40.0; 12],
        at_heights: planes
            .iter()
            .map(|&(height_m, mean)| BedLightAtHeight {
                height_m,
                monthly_mean_dli_mol_m2_day: [mean; 12],
                monthly_baked_mean_dli_mol_m2_day: [mean + 1.0; 12],
            })
            .collect(),
        ..bed_light_fixture("bed-a", 0.0, BRIGHT)
    }
}

#[test]
fn a_light_with_no_planes_is_the_one_every_crop_meets() {
    let light = raised_light(0.35, 30.0, &[]);
    let read = light_for_crop(&light, &crop_of_height(2.0));
    assert!(matches!(read, Cow::Borrowed(_)));
    assert_eq!(*read, light);
}

/// A crop's top is read on the straight line between the planes around it, the ground standing
/// for the plane at 0 m, and above the highest plane it keeps that plane's figures. The shade
/// ratio follows the new mean and the other fields stay the ground's
#[test]
fn a_crop_reads_the_light_between_the_planes_around_its_top() {
    let light = raised_light(0.0, 10.0, &[(0.5, 20.0), (1.0, 30.0)]);
    for (height_m, mean, baked) in [
        (0.0, 10.0, 10.0),
        (0.25, 15.0, 15.5),
        (0.5, 20.0, 21.0),
        (0.75, 25.0, 26.0),
        (1.0, 30.0, 31.0),
        (2.5, 30.0, 31.0),
    ] {
        assert_eq!(
            light_for_crop(&light, &crop_of_height(height_m)).into_owned(),
            BedLight {
                monthly_mean_dli_mol_m2_day: [mean; 12],
                monthly_baked_mean_dli_mol_m2_day: [baked; 12],
                monthly_rsr: [1.0 - mean / 40.0; 12],
                at_heights: Vec::new(),
                ..light.clone()
            },
            "{height_m} m"
        );
    }
}

#[test]
fn the_soil_of_a_raised_bed_lifts_the_crop_by_its_height() {
    // 0.25 m of soil under 0.25 m of crop reads the 0.5 m plane
    let light = raised_light(0.25, 10.0, &[(0.5, 20.0), (1.0, 30.0)]);
    let read = light_for_crop(&light, &crop_of_height(0.25));
    assert_eq!(read.monthly_mean_dli_mol_m2_day, [20.0; 12]);
}

/// A crop that grows up from the soil each year is read at three quarters of its full height, and
/// the soil's own height is added whole
#[test]
fn a_crop_that_grows_up_each_year_is_read_under_its_full_height() {
    let light = raised_light(0.25, 10.0, &[(0.5, 20.0), (1.0, 30.0)]);
    for id in ["lettuce-leaf", "asparagus"] {
        let mut crop = need(id).clone();
        assert_ne!(crop.life_cycle, LifeCycle::WoodyPerennial, "{id}");
        crop.footprint.height_m.typical_m = 1.0;
        let read = light_for_crop(&light, &crop);
        assert_eq!(read.monthly_mean_dli_mol_m2_day, [30.0; 12], "{id}");
        crop.footprint.height_m.typical_m = 2.0 / 3.0;
        let read = light_for_crop(&light, &crop);
        assert_close(read.monthly_mean_dli_mol_m2_day[0], 25.0);
    }
}

#[test]
fn a_light_already_read_for_a_crop_is_read_no_further() {
    let light = raised_light(0.0, 10.0, &[(0.5, 20.0), (1.0, 30.0)]);
    let once = light_for_crop(&light, &crop_of_height(0.25)).into_owned();
    let twice = light_for_crop(&once, &crop_of_height(2.0));
    assert!(matches!(twice, Cow::Borrowed(_)));
    assert_eq!(*twice, once);
}

#[test]
fn dimming_by_the_surroundings_then_reading_is_reading_then_dimming() {
    let light = raised_light(0.35, 10.0, &[(0.5, 22.0), (1.0, 31.0)]);
    for height_m in [0.0, 0.1, 0.4, 3.0] {
        let crop = crop_of_height(height_m);
        let dimmed = recommend::shaded_by_surroundings(&light, 0.3);
        let dimmed_first = light_for_crop(&dimmed, &crop);
        let read_first = recommend::shaded_by_surroundings(&light_for_crop(&light, &crop), 0.3);
        for month in 0..12 {
            assert_close(
                dimmed_first.monthly_mean_dli_mol_m2_day[month],
                read_first.monthly_mean_dli_mol_m2_day[month],
            );
            assert_close(
                dimmed_first.monthly_baked_mean_dli_mol_m2_day[month],
                read_first.monthly_baked_mean_dli_mol_m2_day[month],
            );
            assert_close(
                dimmed_first.monthly_rsr[month],
                read_first.monthly_rsr[month],
            );
        }
        assert_eq!(
            dimmed_first.annual_mean_dli_mol_m2_day,
            read_first.annual_mean_dli_mol_m2_day
        );
    }
}

/// Tomato stands 1.8 m and needs 15 mol/m²/d, so it's judged by the plane above its top, whatever
/// the ground reads
#[test]
fn the_gate_judges_a_crop_on_the_light_at_its_own_height() {
    let tomato = need("tomato");
    let gate = |light: &BedLight| light_gate(tomato, light, &site_fixture(), PERCENTILE);
    // bright at the ground and too dark above it
    let dim_above = raised_light(0.0, 36.0, &[(1.0, 10.0)]);
    assert!(gate(&raised_light(0.0, 36.0, &[])).passed);
    let outcome = gate(&dim_above);
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::DliMinimum { month: 5 })
    );
    assert_eq!(outcome.light.mean_dli_mol_m2_day, 10.0);
    assert_eq!(
        season_light_for(tomato, &dim_above, &site_fixture(), PERCENTILE),
        outcome.light
    );
    // and the other way round
    assert!(!gate(&raised_light(0.0, 10.0, &[])).passed);
    let outcome = gate(&raised_light(0.0, 10.0, &[(1.0, 36.0)]));
    assert!(outcome.passed);
    assert_eq!(outcome.light.mean_dli_mol_m2_day, 36.0);
}

// soil-water.test.ts: a map pH lowers a crop and a typed pH refuses it. A pH off the soil map is
// the native soil's estimate on a 250 m pixel, and a vegetable bed is usually limed. The map lowers
// a crop's standing and a typed pH alone can rule it out

/// `bedAt(phUnits, sourceId)`: the fixture bed with its soil read at one pH from one source
fn bed_at(ph_units: f64, source_id: SoilSource) -> Bed {
    let mut bed = bed_fixture();
    bed.soil.ph_units = ph_units;
    bed.soil.source_id = source_id;
    bed
}

#[test]
fn passes_a_crop_the_map_ph_sits_outside_of_with_the_soil_term_at_zero_and_the_reason() {
    let outcome = soil_water_stage(
        need("tomato"),
        &bed_at(4.8, SoilSource::Soilgrids),
        &site_fixture(),
    );
    assert!(outcome.passed);
    assert_eq!(outcome.fit, 0.0);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::SoilPh)
    );
    assert!(explanation_of(&outcome.limiting).contains("soil map"));
    assert!(explanation_of(&outcome.limiting).contains("4.8"));
}

#[test]
fn refuses_the_same_crop_at_the_same_ph_once_the_visitor_has_typed_it() {
    let outcome = soil_water_stage(
        need("tomato"),
        &bed_at(4.8, SoilSource::User),
        &site_fixture(),
    );
    assert!(!outcome.passed);
    assert_eq!(
        cause_of(&outcome.limiting),
        Some(&LimitingFactorKind::SoilPh)
    );
}

#[test]
fn treats_a_hard_envelope_the_same_way_lowered_on_a_map_ph_refused_on_a_typed_one() {
    let blueberry = need("blueberry");
    assert!(hard_ph_envelope(blueberry));
    let mapped = soil_water_stage(
        blueberry,
        &bed_at(7.5, SoilSource::Soilgrids),
        &site_fixture(),
    );
    assert!(mapped.passed);
    assert_eq!(
        cause_of(&mapped.limiting),
        Some(&LimitingFactorKind::SoilPh)
    );
    assert!(!soil_water_stage(blueberry, &bed_at(7.5, SoilSource::User), &site_fixture()).passed);
}

#[test]
fn says_nothing_about_a_map_ph_inside_the_crop_range() {
    let outcome = soil_water_stage(
        need("tomato"),
        &bed_at(6.5, SoilSource::Soilgrids),
        &site_fixture(),
    );
    assert!(outcome.passed);
    assert_eq!(outcome.fit, 1.0);
    assert_eq!(outcome.limiting, None);
}

/// Each soil finding's sentence. SSURGO is a map as SoilGrids is, and the assumed loam is no map,
/// so it keeps the refusals a typed pH has
#[test]
fn each_soil_finding_says_what_the_typescript_says() {
    let home = site_fixture();
    let tomato = need("tomato");
    let soil = PipelineStage::SoilWater;
    for map in [SoilSource::Soilgrids, SoilSource::Ssurgo] {
        let outcome = soil_water_stage(tomato, &bed_at(4.8, map), &home);
        assert!(outcome.passed, "{map:?}");
        assert_factor(
            &outcome.limiting,
            soil,
            LimitingFactorKind::SoilPh,
            0.0,
            "The soil map reads pH 4.8 here, outside the 5.0 to 7.5 this crop tolerates. Vegetable beds are usually limed to 6 to 7, so this lowers the score and doesn't rule the crop out",
        );
    }
    for typed in [SoilSource::User, SoilSource::Default] {
        let outcome = soil_water_stage(tomato, &bed_at(4.8, typed), &home);
        assert!(!outcome.passed, "{typed:?}");
        assert_factor(
            &outcome.limiting,
            soil,
            LimitingFactorKind::SoilPh,
            0.0,
            "Bed pH 4.8 is outside this crop's tolerated range",
        );
    }
    // blueberry's hard envelope, 4 to 6, against a typed 7.5
    assert_factor(
        &soil_water_stage(need("blueberry"), &bed_at(7.5, SoilSource::User), &home).limiting,
        soil,
        LimitingFactorKind::SoilPh,
        0.0,
        "This crop needs soil between pH 4.0 and 6.0. This bed measures 7.5",
    );
}

/// Leaf lettuce, FAO-56 p of 0.3, in a bed with no water at Phoenix: it passes with the reason, and
/// its penalty is its sensitivity times the site's dryness times 0.35. The same bed on drip costs
/// nothing and says nothing
#[test]
fn a_drought_sensitive_crop_without_irrigation_pays_for_a_dry_site_and_hears_why() {
    let phoenix = hot_desert_site_fixture();
    let lettuce = need("lettuce-leaf");
    assert_eq!(lettuce.roots.depletion_fraction, 0.3);
    let mut unwatered = bed_fixture();
    unwatered.irrigation.available = false;
    let outcome: SoilWaterOutcome = soil_water_stage(lettuce, &unwatered, &phoenix);
    // two thirds of the sensitivity, on a dryness of 0.4 + 0.6 x 0.9
    let penalty = ((0.5 - 0.3) / 0.3) * (0.4 + (1.0 - 0.4) * 0.9) * 0.35;
    assert!(outcome.passed);
    assert_eq!(outcome.fit, 1.0);
    assert_close(outcome.drought_penalty, penalty);
    assert_factor(
        &outcome.limiting,
        PipelineStage::SoilWater,
        LimitingFactorKind::Water,
        1.0 - penalty,
        "Drought-sensitive crop with no irrigation on a site whose season deficit index is 0.90. Panel shade cuts evaporative demand and doesn't replace watering",
    );
    let watered = soil_water_stage(lettuce, &bed_fixture(), &phoenix);
    assert_eq!((watered.drought_penalty, watered.limiting), (0.0, None));
}

// The shapes on the boundary

/// The variant's place in the union, so a kind added without a case here fails to compile
fn variant_index(cause: &LimitingFactorKind) -> usize {
    match cause {
        LimitingFactorKind::FaoEcocrop { .. } => 0,
        LimitingFactorKind::Hardiness => 1,
        LimitingFactorKind::Chill => 2,
        LimitingFactorKind::Photoperiod { .. } => 3,
        LimitingFactorKind::ColdWinter => 4,
        LimitingFactorKind::SeasonGdd => 5,
        LimitingFactorKind::DliMinimum { .. } => 6,
        LimitingFactorKind::DliDisorderCeiling { .. } => 7,
        LimitingFactorKind::DliSurvivalCeiling => 8,
        LimitingFactorKind::MaxDesignRsr => 9,
        LimitingFactorKind::SoilPh => 10,
        LimitingFactorKind::Water => 11,
        LimitingFactorKind::Footprint => 12,
        LimitingFactorKind::RootDepth => 13,
        LimitingFactorKind::Rotation { .. } => 14,
        LimitingFactorKind::SharedPestOrPathogen { .. } => 15,
        LimitingFactorKind::LowCombinedScore => 16,
    }
}

/// Every cause writes its `kind` tag and its fields as the TypeScript union spells them, and reads
/// back to the same value
#[test]
fn every_limiting_factor_kind_round_trips_through_json_with_its_tag_and_fields() {
    let cases = [
        (
            LimitingFactorKind::FaoEcocrop {
                parameter: EcocropParameter::CycleLength,
            },
            json!({ "kind": "fao-ecocrop", "parameter": "cycle-length" }),
        ),
        (
            LimitingFactorKind::Hardiness,
            json!({ "kind": "hardiness" }),
        ),
        (LimitingFactorKind::Chill, json!({ "kind": "chill" })),
        (
            photoperiod(PhotoperiodRefusal::Frost),
            json!({ "kind": "photoperiod", "reason": "frost" }),
        ),
        (
            photoperiod(PhotoperiodRefusal::Latitude),
            json!({ "kind": "photoperiod", "reason": "latitude" }),
        ),
        (
            LimitingFactorKind::ColdWinter,
            json!({ "kind": "cold-winter" }),
        ),
        (
            LimitingFactorKind::SeasonGdd,
            json!({ "kind": "season-gdd" }),
        ),
        (
            LimitingFactorKind::DliMinimum { month: 4 },
            json!({ "kind": "dli-minimum", "month": 4 }),
        ),
        (
            LimitingFactorKind::DliDisorderCeiling { month: 7 },
            json!({ "kind": "dli-disorder-ceiling", "month": 7 }),
        ),
        (
            LimitingFactorKind::DliSurvivalCeiling,
            json!({ "kind": "dli-survival-ceiling" }),
        ),
        (
            LimitingFactorKind::MaxDesignRsr,
            json!({ "kind": "max-design-rsr" }),
        ),
        (LimitingFactorKind::SoilPh, json!({ "kind": "soil-ph" })),
        (LimitingFactorKind::Water, json!({ "kind": "water" })),
        (
            LimitingFactorKind::Footprint,
            json!({ "kind": "footprint" }),
        ),
        (
            LimitingFactorKind::RootDepth,
            json!({ "kind": "root-depth" }),
        ),
        (
            LimitingFactorKind::Rotation {
                pathogen: "Plasmodiophora brassicae".to_owned(),
            },
            json!({ "kind": "rotation", "pathogen": "Plasmodiophora brassicae" }),
        ),
        (
            LimitingFactorKind::SharedPestOrPathogen {
                with_crop_id: "tomato".to_owned(),
            },
            json!({ "kind": "shared-pest-or-pathogen", "withCropId": "tomato" }),
        ),
        (
            LimitingFactorKind::LowCombinedScore,
            json!({ "kind": "low-combined-score" }),
        ),
    ];
    let covered: BTreeSet<usize> = cases
        .iter()
        .map(|(cause, _)| variant_index(cause))
        .collect();
    assert_eq!(covered, (0..17).collect());
    for (cause, written) in cases {
        assert_eq!(
            serde_json::to_value(&cause).expect("a cause writes"),
            written,
            "{cause:?}"
        );
        assert_eq!(
            serde_json::from_value::<LimitingFactorKind>(written).expect("a cause reads"),
            cause
        );
    }
}

/// An object's keys, sorted, whatever order serde_json keeps them in
fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an outcome writes an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

/// The outcomes write the keys the TypeScript reads, `cycle-length` and the camelCase fields
/// included, and read back to the same value
#[test]
fn the_outcomes_write_the_keys_the_typescript_reads() {
    assert_eq!(
        serde_json::to_value(PASSED).expect("an outcome writes"),
        json!({ "passed": true, "limiting": null })
    );
    let refused = climate_gate(need("ramps"), &hot_desert_site_fixture(), P20);
    let written = serde_json::to_value(&refused).expect("an outcome writes");
    assert_eq!(written["limiting"]["stage"], "climate-gate");
    assert_eq!(
        written["limiting"]["cause"],
        json!({ "kind": "fao-ecocrop", "parameter": "temperature" })
    );
    assert_eq!(
        serde_json::from_value::<GateOutcome>(written).expect("an outcome reads"),
        refused
    );

    let score = ecocrop_membership(&envelope(), &observation(), false);
    let written = serde_json::to_value(score).expect("a score writes");
    assert_eq!(
        keys(&written),
        ["byParameter", "limitingParameter", "overall"]
    );
    assert_eq!(
        keys(&written["byParameter"]),
        ["cycle-length", "koppen", "rainfall", "temperature"]
    );
    assert_eq!(written["limitingParameter"], "temperature");
    assert_eq!(
        serde_json::from_value::<MembershipScore>(written).expect("a score reads"),
        score
    );
    assert_eq!(
        keys(&serde_json::to_value(observation()).expect("an observation writes")),
        [
            "annualRainfallMm",
            "koppenCode",
            "meanTempC",
            "seasonLengthDays"
        ]
    );

    let light = light_gate(
        need("tomato"),
        &bed_light_fixture("bed-panels", 0.25, BRIGHT),
        &site_fixture(),
        PERCENTILE,
    );
    let written = serde_json::to_value(&light).expect("an outcome writes");
    assert_eq!(
        keys(&written),
        ["fit", "light", "limiting", "passed", "shadeBenefitBonus"]
    );
    assert_eq!(
        serde_json::from_value::<LightGateOutcome>(written).expect("an outcome reads"),
        light
    );

    let soil = soil_water_stage(
        need("tomato"),
        &bed_at(4.8, SoilSource::Soilgrids),
        &site_fixture(),
    );
    let written = serde_json::to_value(&soil).expect("an outcome writes");
    assert_eq!(
        keys(&written),
        ["droughtPenalty", "fit", "limiting", "passed"]
    );
    assert_eq!(written["limiting"]["stage"], "soil-water");
    assert_eq!(
        serde_json::from_value::<SoilWaterOutcome>(written).expect("an outcome reads"),
        soil
    );
}

// The graded pathways through the recommender, ported from the four cases of
// `src/recommend/water.test.ts` that asked these stages from the water side. They left that file
// with the TypeScript stages they called

/// The fixture site at a water index, limited from the 0.35 threshold up, as the water tests grade it
fn site_at_index(index: f64, heat_days: Option<f64>) -> Site {
    let mut site = site_fixture();
    site.water_limitation.index = index;
    site.water_limitation.limited = index >= agv_agro::water::WATER_LIMITED_INDEX;
    if let Some(days) = heat_days {
        site.heat_days_above_30c = days;
    }
    site
}

const TEMPERATE_INDEX: f64 = 0.2;
const SEMI_ARID_INDEX: f64 = 0.5;
const ARID_INDEX: f64 = 0.8;

/// A season light carrying only its shade, which is all the bonus reads of it
fn season_light_with_rsr(cumulative_rsr: f64) -> SeasonLight {
    let written: SeasonLight = serde_json::from_str(SEASON_LIGHT).expect("season-light.json reads");
    SeasonLight {
        cumulative_rsr,
        ..written
    }
}

#[test]
fn gives_an_arid_site_a_strictly_larger_shade_benefit_bonus_than_a_temperate_one() {
    let lettuce = need("lettuce-leaf");
    let shaded = season_light_with_rsr(0.4);
    let temperate = shade_benefit_bonus(
        lettuce,
        &site_at_index(TEMPERATE_INDEX, Some(80.0)),
        &shaded,
    );
    let semi_arid = shade_benefit_bonus(
        lettuce,
        &site_at_index(SEMI_ARID_INDEX, Some(80.0)),
        &shaded,
    );
    let arid = shade_benefit_bonus(lettuce, &site_at_index(ARID_INDEX, Some(80.0)), &shaded);
    assert_eq!(temperate, 0.0);
    assert!(semi_arid > temperate);
    assert!(arid > semi_arid);
}

/// The bonus is a claim that SHADE helps this crop here, so a bed with none of it earns none of the
/// bonus, and it grows with the shade, the axis the yield response is defined on
#[test]
fn pays_nothing_for_shade_a_bed_doesnt_have_however_hot_and_dry_the_site() {
    let lettuce = need("lettuce-leaf");
    let arid = site_at_index(ARID_INDEX, Some(195.0));
    let open = shade_benefit_bonus(lettuce, &arid, &season_light_with_rsr(0.02));
    let light_shade = shade_benefit_bonus(lettuce, &arid, &season_light_with_rsr(0.15));
    let shaded = shade_benefit_bonus(lettuce, &arid, &season_light_with_rsr(0.4));
    assert!(open < 0.005);
    assert!(shaded > open);
    assert!(shaded > light_shade);
}

/// Measured at Phoenix on a bed reading 42 mol/m2/d: okra beat ramps on climate fit 0.840 to 0.700
/// and lost the total anyway, because ramps collected a shade bonus for shade that bed doesn't have
#[test]
fn doesnt_let_a_shade_bonus_outrank_a_better_climate_fit_in_open_sun() {
    let shade_lover = need("ramps");
    let heat_lover = need("okra");
    let desert = site_at_index(ARID_INDEX, Some(195.0));
    assert!(shade_lover.light.shade_benefiting_when_water_limited);
    let in_sun = shade_benefit_bonus(shade_lover, &desert, &season_light_with_rsr(0.02));
    // the gap an in-sun bonus would close: climate fit differs by 0.14, weighted at 0.25
    assert!(in_sun < 0.035 * 0.25);
    // under a real canopy the bonus is still there, because the mechanism is real
    assert!(shade_benefit_bonus(shade_lover, &desert, &season_light_with_rsr(0.4)) > in_sun * 10.0);
    // a crop that doesn't benefit from shade never collects it, shaded or not
    assert_eq!(
        shade_benefit_bonus(heat_lover, &desert, &season_light_with_rsr(0.4)),
        0.0
    );
}

#[test]
fn grades_the_drought_penalty_on_a_curve() {
    let mut rainfed = bed_fixture();
    rainfed.irrigation = Irrigation {
        method: IrrigationMethod::None,
        available: false,
        applied_mm_per_year: 0.0,
    };
    let lettuce = need("lettuce-leaf");
    assert_close_to(dryness_of(&site_at_index(0.0, None)), 0.4, 6);
    assert_close_to(dryness_of(&site_at_index(1.0, None)), 1.0, 6);
    let temperate = drought_penalty_for(lettuce, &rainfed, &site_at_index(TEMPERATE_INDEX, None));
    let arid = drought_penalty_for(lettuce, &rainfed, &site_at_index(ARID_INDEX, None));
    assert!(temperate > 0.0);
    assert!(arid > temperate);
}
