//! The crop calendar held to the TypeScript it was ported from.
//!
//! Every case of `src/recommend/calendar.test.ts` is here one to one, under the same name and in
//! the same order, except the last two of its `determinism` block: they reach `autoRecommend` and
//! `calendarConfidence` in `src/recommend/auto.ts`, which has no Rust port yet. After them come a
//! serialization case for each `CalendarBasis` and `CalendarFeasibility` variant, one for a whole
//! calendar, and fourteen cases for branches no case of the test file reaches, each worked by hand
//! from `calendar.ts` with the working above it. The crops come from `data/crops.resolved.json`
//! and the default site from `tests/fixtures/site.json`, read with `include_str!` because the
//! library never reads a file. The testkit's Phoenix and Pune, its bed light, and the sites the
//! tests build inline are built here from the same figures

use std::fmt::Debug;
use std::sync::OnceLock;

use agv_agro::calendar::{
    adequate_light_window, bed_calendar, citations_for, crop_calendar, frost_hardy,
    indoor_raising_days, short_day_harvest_lag, site_maturity_days, succession_days,
    wet_season_note, BedCalendar, CalendarBasis, CalendarFeasibility, CropCalendar, DatedBy,
    FrostAnchor, HarvestWindow, LightWindow, PlantingMethod, PlantingWindow, SeasonShortfall,
    ShortDayLag, CALENDAR_PROVENANCE_NOTE, FALL_HARVEST_NO_ROOM_NOTE, FROST_FREE_NOTE,
    SOIL_PROXY_NOTE,
};
use agv_agro::cited::Cited;
use agv_agro::clock::{forward_days, math_round, season_anchors, season_origin};
use agv_agro::stages::{photoperiod_gate, season_gdd_gate};
use agv_agro::types::ExceedancePercentile::{P10, P20, P50};
use agv_agro::types::{
    BedLight, BedLightAtHeight, Crop, DtmReference, ExceedancePercentile, GrowingWindow,
    LightHomogeneity, PerennialHarvest, PhotoperiodTrigger, RasterQuality, Site, SkySubdivision,
    WeatherSourceId,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");

const PERCENTILES: [ExceedancePercentile; 5] = [
    P10,
    P20,
    ExceedancePercentile::P30,
    ExceedancePercentile::P40,
    P50,
];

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

/// `need(catalog, id)` from the test file
fn need(id: &str) -> &'static Crop {
    catalog()
        .iter()
        .find(|crop| crop.id == id)
        .unwrap_or_else(|| panic!("missing fixture crop {id}"))
}

/// `value.kind`, the tag a member of a union writes
fn kind<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value).expect("the value writes as JSON")["kind"]
        .as_str()
        .expect("the value carries a kind")
        .to_owned()
}

/// `cited.citations`
fn citations_of(cited: &Cited<f64>) -> &[String] {
    match cited {
        Cited::Verbatim { citations, .. }
        | Cited::Derived { citations, .. }
        | Cited::Inferred { citations, .. }
        | Cited::Computed { citations, .. }
        | Cited::Unsourced { citations, .. } => citations,
    }
}

// The testkit's sites

/// `tests/fixtures/site.json`, which is `siteFixture()` itself
fn site_json() -> Value {
    serde_json::from_str(SITE).expect("site.json is JSON")
}

/// `{ ...base, ...layer }`: the layer's top-level keys over the base's
fn spread(mut base: Value, layer: Value) -> Value {
    let Value::Object(layer) = layer else {
        panic!("a layer of overrides is an object");
    };
    for (key, value) in layer {
        base[key.as_str()] = value;
    }
    base
}

/// `siteFixture(overrides)` from `src/recommend/testkit.ts`: each layer's top-level keys over the
/// default site in turn, the shallow spread the testkit makes
fn site_with(layers: Vec<Value>) -> Site {
    let site = layers.into_iter().fold(site_json(), spread);
    serde_json::from_value(site).expect("the fixture site reads as a site")
}

fn site_fixture() -> Site {
    site_with(Vec::new())
}

/// `{ ...siteFixture().normals, ...overrides }`
fn normals_with(overrides: Value) -> Value {
    spread(site_json()["normals"].clone(), overrides)
}

fn location(latitude_deg: f64, longitude_deg: f64) -> Value {
    json!({ "latitudeDeg": latitude_deg, "longitudeDeg": longitude_deg })
}

/// A record keyed by percentile, as JSON writes the TypeScript's `Record<ExceedancePercentile, T>`
fn by_percentile(values: [u32; 5]) -> Value {
    let [p10, p20, p30, p40, p50] = values;
    json!({ "10": p10, "20": p20, "30": p30, "40": p40, "50": p50 })
}

/// `[{ ...FROST_EVERY_YEAR, thresholdC: 0, lastSpringFreeze, firstFallFreeze, frostFreeDays }]`, a
/// record that frosts every year, which is what every hand-written curve in the tests is
fn frost_every_year(
    last_spring_freeze: [u32; 5],
    first_fall_freeze: [u32; 5],
    frost_free_days: [u32; 5],
) -> Value {
    json!([{
        "frostFree": { "10": false, "20": false, "30": false, "40": false, "50": false },
        "frostYears": 30,
        "thresholdC": 0,
        "lastSpringFreeze": by_percentile(last_spring_freeze),
        "firstFallFreeze": by_percentile(first_fall_freeze),
        "frostFreeDays": by_percentile(frost_free_days),
    }])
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
    site_with(vec![phoenix()])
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
            "lastSpringFreeze": by_percentile([1; 5]),
            "firstFallFreeze": by_percentile([365; 5]),
            "frostFreeDays": by_percentile([365; 5]),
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
    site_with(vec![pune(), overrides])
}

/// `{ ...frostFreeSiteFixture().normals, ...overrides }`
fn pune_normals_with(overrides: Value) -> Value {
    spread(pune()["normals"].clone(), overrides)
}

// The testkit's bed light

/// The testkit's temperate open-sky shape, peaking at 36 in July
const SUMMER_SHAPE: [f64; 12] = [
    4.0, 7.0, 12.0, 20.0, 28.0, 34.0, 36.0, 32.0, 24.0, 14.0, 6.0, 3.0,
];

/// `openSkyDli(peak)`
fn open_sky_dli(peak: f64) -> [f64; 12] {
    SUMMER_SHAPE.map(|value| (value / 36.0) * peak)
}

/// `bedLightFixture(bedId, rsr, peak, open)`: every under-array month is the open sky's times one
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

/// `bedLightFixture('bed-a', rsr, 36, site.normals.monthlyMeanDliMolM2Day)`, a bed under the site's
/// own open sky: `ownLight` and `lightOf` in the test file
fn own_light(site: &Site, rsr: f64) -> BedLight {
    let open: [f64; 12] = site
        .normals
        .monthly_mean_dli_mol_m2_day
        .as_slice()
        .try_into()
        .expect("twelve months of light");
    bed_light_fixture("bed-a", rsr, open)
}

// The test file's own helpers

/// `calendarFor(crop, percentile, rsr, site)`, whose defaults are the 20 percent level, an open
/// bed and `siteFixture()`
fn calendar_for(
    crop: &Crop,
    percentile: ExceedancePercentile,
    rsr: f64,
    site: &Site,
) -> CropCalendar {
    crop_calendar(
        crop,
        site,
        &bed_light_fixture("bed-a", rsr, open_sky_dli(36.0)),
        percentile,
    )
}

/// `calendarFor(crop)`
fn default_calendar(crop: &Crop) -> CropCalendar {
    calendar_for(crop, P20, 0.0, &site_fixture())
}

/// `sowDay(calendar)`: the recommended day of the first window that isn't an indoor start
fn sow_day(calendar: &CropCalendar) -> f64 {
    calendar
        .plantings
        .iter()
        .find(|planting| planting.method != PlantingMethod::StartIndoors)
        .expect("no sowing window")
        .recommended
}

/// Days from the first thing the gardener does to the first thing they pick
fn seed_to_harvest_days(calendar: &CropCalendar) -> f64 {
    forward_days(
        calendar
            .plantings
            .first()
            .map_or(0.0, |planting| planting.recommended),
        calendar.harvest.start,
    )
}

/// `withThermal(crop, { dtmReference })`
fn with_dtm_reference(crop: &Crop, dtm_reference: DtmReference) -> Crop {
    let mut thermal = crop.thermal.expect("crop has no thermal requirement");
    thermal.dtm_reference = dtm_reference;
    Crop {
        thermal: Some(thermal),
        ..crop.clone()
    }
}

/// `calendar.plantings.find((planting) => planting.method === method)`
fn planting_of(calendar: &CropCalendar, method: PlantingMethod) -> Option<&PlantingWindow> {
    calendar
        .plantings
        .iter()
        .find(|planting| planting.method == method)
}

/// `basis.kind === 'days-to-maturity' ? basis.backedOffDays : 0`
fn backed_off_days(basis: &CalendarBasis) -> f64 {
    match basis {
        CalendarBasis::DaysToMaturity { backed_off_days } => *backed_off_days,
        _ => 0.0,
    }
}

/// `expect(calendar.notes).toContain(note)`
fn has_note(calendar: &CropCalendar, note: &str) -> bool {
    calendar.notes.iter().any(|candidate| candidate == note)
}

// frost-anchored dates

#[test]
fn moves_every_date_with_the_risk_percentile_and_never_hardcodes_one() {
    let crop = need("lettuce-leaf");
    let site = site_fixture();
    let days: Vec<f64> = PERCENTILES
        .iter()
        .map(|&percentile| sow_day(&calendar_for(crop, percentile, 0.0, &site)))
        .collect();
    // the fixture curve moves the last spring freeze 130 -> 110 as risk rises
    let mut descending = days.clone();
    descending.sort_by(|a, b| b.total_cmp(a));
    assert_eq!(days, descending);
    assert!(days[0] > days[4]);
    for percentile in PERCENTILES {
        assert_eq!(
            calendar_for(crop, percentile, 0.0, &site).frost_risk_percentile,
            percentile
        );
    }
}

#[test]
fn offsets_a_hardy_crop_before_the_last_frost_and_a_tender_crop_after_it() {
    let anchors = season_anchors(&site_fixture(), P20);
    assert_eq!(anchors.last_spring_freeze, 125.0);
    assert_eq!(anchors.frost_free_days, 155.0);

    let pea = need("pea-garden");
    assert!(pea.frost_offset_days < 0.0);
    let calendar = default_calendar(pea);
    let basis = &calendar.plantings[0].basis;
    assert_eq!(kind(basis), "frost-offset");
    let percentile = match basis {
        CalendarBasis::FrostOffset { percentile, .. } => Some(*percentile),
        _ => None,
    };
    assert_eq!(percentile, Some(P20));
    assert_eq!(
        sow_day(&calendar),
        anchors.last_spring_freeze + pea.frost_offset_days
    );

    let tomato = need("tomato");
    assert!(tomato.frost_offset_days > 0.0);
    assert_eq!(
        sow_day(&default_calendar(tomato)),
        anchors.last_spring_freeze + tomato.frost_offset_days
    );
}

#[test]
fn reads_a_southern_hemisphere_season_that_wraps_the_year_boundary() {
    let southern = site_with(vec![json!({
        "location": location(-33.9, 151.0),
        "frost": frost_every_year(
            [288, 283, 278, 273, 268],
            [100, 105, 110, 115, 120],
            [177, 187, 197, 207, 217],
        ),
        "normals": normals_with(json!({
            "monthlyMeanTempC": [24, 23, 19, 12, 6, 0, -2, 0, 5, 11, 17, 22],
        })),
    })]);
    let anchors = season_anchors(&southern, P20);
    assert_eq!(anchors.frost_free_days, 187.0);
    assert_eq!(
        forward_days(anchors.last_spring_freeze, anchors.first_fall_freeze),
        187.0
    );
}

// the season origin
//
// Every date here is a forward distance from the season origin, so an origin that lands inside the
// season it's meant to precede reverses the pair it separates. A fixed lead before the last spring
// freeze does exactly that at a hot site: Phoenix freezes on day 35, so a 120 day lead would wrap
// back to day 280 and a cucumber with a 164 day planting window would be refused
// `season-too-short` by 201 days at a site with a 305 day frost-free season

const ORIGIN_PHOENIX_MEAN_TEMP_C: [f64; 12] = [
    11.7, 13.7, 17.7, 22.3, 27.6, 33.0, 35.0, 34.2, 30.9, 24.2, 16.9, 11.3,
];

/// The block's own `phoenix()`, its figures over the default site
fn origin_phoenix() -> Site {
    site_with(vec![json!({
        "location": location(33.45, -112.07),
        "koppenCode": "BWh",
        "heatDaysAbove30C": 198,
        "hardiness": [{ "scheme": "usda-2023", "extremeMinTempC": -3, "zoneLabel": "9b" }],
        "normals": normals_with(json!({
            "monthlyMeanTempC": ORIGIN_PHOENIX_MEAN_TEMP_C,
            "monthlyMeanDliMolM2Day": [
                25.4, 32.3, 43.6, 54.4, 60.2, 62.5, 55.6, 50.5, 44.9, 37.1, 28, 22.9,
            ],
        })),
        "frost": frost_every_year(
            [40, 35, 23, 17, 9],
            [334, 340, 347, 351, 353],
            [294, 305, 324, 334, 344],
        ),
        "seasonGdd": season_at_every_level(6609, 4170),
    })])
}

#[test]
fn sits_at_the_coldest_point_of_the_year_with_no_fixed_lead_into_it() {
    // December is Phoenix's coldest month, and its midpoint is day 350
    assert_eq!(season_origin(&ORIGIN_PHOENIX_MEAN_TEMP_C), 350.0);
    assert_eq!(season_anchors(&origin_phoenix(), P20).origin, 350.0);
}

#[test]
fn doesnt_move_with_the_risk_percentile_unlike_everything_else_on_the_anchors() {
    let site = origin_phoenix();
    let origins: Vec<f64> = PERCENTILES
        .iter()
        .map(|&percentile| season_anchors(&site, percentile).origin)
        .collect();
    assert!(origins.iter().all(|&origin| origin == origins[0]));
}

#[test]
fn leaves_a_long_hot_season_open_read_front_to_back() {
    let site = origin_phoenix();
    let light = bed_light_fixture("bed-a", 0.0, open_sky_dli(60.0));
    for id in ["cucumber", "bean-runner", "eggplant"] {
        let crop = need(id);
        for percentile in [P20, P50] {
            let calendar = crop_calendar(crop, &site, &light, percentile);
            let label = format!("{id} at p{}", u8::from(percentile));
            assert_ne!(kind(&calendar.feasibility), "season-too-short", "{label}");
            assert!(!calendar.plantings.is_empty(), "{label}");
        }
    }
}

#[test]
fn is_defined_wherever_a_coldest_month_is_including_a_flat_tropical_year() {
    assert_eq!(season_origin(&[26.0; 12]), 16.0);
    // southern hemisphere: the year turns over in July
    assert_eq!(
        season_origin(&[24.0, 23.0, 19.0, 12.0, 6.0, 0.0, -2.0, 0.0, 5.0, 11.0, 17.0, 22.0]),
        197.0
    );
}

// a mild-winter site where the frost offset reaches past the origin
//
// Seville: a winter mild enough that the last spring freeze, day 17, falls a day after the day 16
// origin. A cool-season crop's negative frost offset then reaches back past the origin: unclamped,
// pea's -14 days lands on day 3, which reads as 352 days forward from the origin and leaves the
// planting window negative

fn seville() -> Site {
    site_with(vec![json!({
        "location": location(37.39, -5.99),
        "normals": normals_with(json!({
            "monthlyMeanTempC": [11, 12.6, 15.4, 17.3, 21, 25.2, 28.2, 28, 25, 20.4, 15.1, 12.2],
            "monthlyMinTempC": [5.7, 6.9, 9.3, 11, 14.3, 18, 20.3, 20.4, 18.5, 14.8, 10, 7.2],
            "monthlyMaxTempC": [16.3, 18.3, 21.8, 23.6, 27.6, 32.5, 36, 35.6, 31.6, 26, 20.2, 17.1],
        })),
        // `{ ...siteFixture().frost[0], ... }`, whose other fields are a record that frosts every
        // year at 0 C
        "frost": frost_every_year([17; 5], [365; 5], [348; 5]),
        "seasonGdd": season_at_every_level(5500, 3400),
    })])
}

#[test]
fn fits_a_cool_season_crop_and_plants_a_hardy_perennial_in_its_own_spring_window() {
    let site = seville();
    let light = bed_light_fixture(
        "bed-1",
        0.0,
        [
            18.0, 24.0, 32.0, 40.0, 46.0, 50.0, 50.0, 45.0, 37.0, 27.0, 20.0, 16.0,
        ],
    );

    let pea = crop_calendar(need("pea-garden"), &site, &light, P20);
    assert_eq!(kind(&pea.feasibility), "fits");
    assert!(!pea.plantings.is_empty());

    let anchors = season_anchors(&site, P20);
    let thyme = crop_calendar(need("thyme"), &site, &light, P20);
    let transplant =
        planting_of(&thyme, PlantingMethod::TransplantOut).expect("no transplant window");
    // thyme's own catalog window opens in April (day 91, 75 days forward of the origin) once the
    // clamp stops the frost candidate from outrunning it. Unclamped this lands on day 361
    assert!(forward_days(anchors.origin, transplant.recommended) <= 100.0);
}

// dtmReference

#[test]
fn adds_the_raising_period_to_a_direct_sow_only_when_the_dtm_starts_at_transplant() {
    let base = need("tomato");
    let raising = indoor_raising_days(base.dli_class);
    assert!(raising > 0.0);

    let from_transplant = default_calendar(&with_dtm_reference(base, DtmReference::Transplant));
    let from_sow = default_calendar(&with_dtm_reference(base, DtmReference::Sow));

    // same crop, same site: the reference point alone moves seed to harvest by the raising period
    assert_eq!(
        seed_to_harvest_days(&from_transplant) - seed_to_harvest_days(&from_sow),
        raising
    );
    assert_eq!(
        seed_to_harvest_days(&from_sow),
        site_maturity_days(base, &site_fixture(), P20)
    );
}

#[test]
fn starts_a_transplant_referenced_crop_indoors_ahead_of_the_transplant_date() {
    let crop = need("tomato");
    let calendar = default_calendar(crop);
    let indoors = planting_of(&calendar, PlantingMethod::StartIndoors);
    let out = planting_of(&calendar, PlantingMethod::TransplantOut);
    assert!(indoors.is_some());
    assert!(out.is_some());
    assert_eq!(
        forward_days(
            indoors.map_or(0.0, |planting| planting.recommended),
            out.map_or(0.0, |planting| planting.recommended),
        ),
        indoor_raising_days(crop.dli_class)
    );
}

#[test]
fn never_double_counts_the_raising_period_on_a_sow_referenced_crop() {
    let crop = need("bean-bush");
    let calendar = default_calendar(crop);
    assert_eq!(
        crop.thermal.map(|thermal| thermal.dtm_reference),
        Some(DtmReference::Sow)
    );
    assert!(!calendar
        .plantings
        .iter()
        .any(|planting| planting.method == PlantingMethod::StartIndoors));
    assert_eq!(
        backed_off_days(&calendar.harvest.basis),
        site_maturity_days(crop, &site_fixture(), P20)
    );
}

#[test]
fn picks_a_tomato_sooner_than_at_the_old_heat_need_never_before_its_catalog_days() {
    let tomato = need("tomato");
    let calendar = default_calendar(tomato);
    let set_out = planting_of(&calendar, PlantingMethod::TransplantOut).expect("tomato is set out");
    let days = forward_days(set_out.recommended, calendar.harvest.start);
    // at 12 degree-days a catalog day this site's 1600 over 155 days gave 93
    assert!(days < 93.0, "{days}");
    assert!(
        tomato
            .thermal
            .is_some_and(|thermal| days >= thermal.days_to_maturity),
        "{days}"
    );
}

// feasibility

#[test]
fn reports_season_too_short_with_a_shortfall_and_gives_no_optimistic_date() {
    let crop = need("watermelon");
    let short = site_with(vec![json!({
        "frost": frost_every_year(
            [150, 148, 146, 144, 142],
            [220, 222, 224, 226, 228],
            [70, 74, 78, 82, 86],
        ),
        "seasonGdd": season_at_every_level(900, 600),
    })]);
    let calendar = crop_calendar(
        crop,
        &short,
        &bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0)),
        P20,
    );
    assert_eq!(kind(&calendar.feasibility), "season-too-short");
    if let CalendarFeasibility::SeasonTooShort { shortfall_days, .. } = calendar.feasibility {
        assert!(shortfall_days > 0.0);
    }
    assert!(calendar.plantings.is_empty());
    assert!(calendar.successions.is_empty());
}

#[test]
fn asks_for_an_indoor_start_when_only_a_transplant_fits_the_season() {
    let crop = with_dtm_reference(need("pepper-sweet"), DtmReference::Sow);
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [152, 150, 148, 146, 144],
            [208, 210, 212, 214, 216],
            [56, 60, 64, 68, 72],
        ),
    })]);
    let calendar = crop_calendar(
        &crop,
        &site,
        &bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0)),
        P20,
    );
    assert_eq!(kind(&calendar.feasibility), "needs-indoor-start");
    if let CalendarFeasibility::NeedsIndoorStart { weeks_before } = calendar.feasibility {
        assert!(weeks_before > 0.0);
    }
    assert_eq!(
        calendar.plantings.first().map(|planting| planting.method),
        Some(PlantingMethod::StartIndoors)
    );
    // the DTM already runs from sowing, so raising indoors must not extend it
    assert_eq!(
        seed_to_harvest_days(&calendar),
        site_maturity_days(&crop, &site, P20)
    );
}

/// A crop after a cold spring. The last freeze is on day 110 and the soil proxy reaches basil's 13 C
/// on day 151, so 79 of the 120 frost-free days are left from its first planting day. `supply` is
/// the season's degree-days over 10 C, against basil's need of 600
fn after_a_cold_spring(crop: &Crop, supply: u32) -> CropCalendar {
    let site = site_with(vec![json!({
        "frost": frost_every_year([110; 5], [230; 5], [120; 5]),
        "normals": normals_with(json!({
            "monthlyMeanTempC": [-4, -2, 2, 7, 11, 15, 18, 17, 13, 8, 3, -2],
        })),
        "seasonGdd": season_at_every_level(1800, supply),
    })]);
    calendar_for(crop, P20, 0.0, &site)
}

/// Each planting's method with its first and last day
fn windows_of(calendar: &CropCalendar) -> Vec<(PlantingMethod, f64, f64)> {
    calendar
        .plantings
        .iter()
        .map(|planting| (planting.method, planting.earliest, planting.latest))
        .collect()
}

/// At 6 degree-days a day basil takes 100 days from sowing. That passes the count against 120
/// frost-free days and runs 21 past the freeze from day 151. With 28 of them under cover, 72 in the
/// field fit with 7 to spare. At 5 a day it takes 120, too many either way, and the shortfall is the
/// one sown outside, 41 days
#[test]
fn falls_back_to_an_indoor_start_when_a_crop_that_passes_the_count_has_no_room_sown_outside() {
    let calendar = after_a_cold_spring(need("basil"), 720);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::NeedsIndoorStart { weeks_before: 4.0 }
    );
    assert_eq!(
        windows_of(&calendar),
        [
            (PlantingMethod::StartIndoors, 123.0, 130.0),
            (PlantingMethod::TransplantOut, 151.0, 158.0),
        ]
    );
    assert_eq!(
        (calendar.harvest.start, calendar.harvest.end),
        (223.0, 230.0)
    );
    assert_eq!(
        calendar.notes,
        [
            CALENDAR_PROVENANCE_NOTE,
            "The heat supply here stretches maturity from the catalog's 60 days to about 100",
            SOIL_PROXY_NOTE,
        ]
    );
    let neither = after_a_cold_spring(need("basil"), 600);
    assert_eq!(
        neither.feasibility,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: 41.0,
            reason: SeasonShortfall::Frost,
        }
    );
    assert!(neither.plantings.is_empty());
}

/// At 10 degree-days a day basil takes its catalog 60 days, which fit from day 151 with 19 to spare
#[test]
fn sows_a_crop_outside_when_it_fits_from_its_first_planting_day() {
    let calendar = after_a_cold_spring(need("basil"), 1200);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 19.0 }
    );
    assert_eq!(
        windows_of(&calendar),
        [(PlantingMethod::DirectSow, 151.0, 170.0)]
    );
    assert_eq!(
        (calendar.harvest.start, calendar.harvest.end),
        (211.0, 230.0)
    );
}

/// Okra with its heat written out, so a change to the catalog leaves these cases be. Its 432
/// degree-days over 12.8 C in 60 days are 600 over 10 C, the need the season gate holds
fn okra() -> Crop {
    let mut okra = need("okra").clone();
    let thermal = okra.thermal.as_mut().expect("okra carries thermal figures");
    thermal.gdd_base_c = 12.8;
    thermal.gdd_to_maturity = 432.0;
    thermal.days_to_maturity = 60.0;
    okra
}

/// The test site's 155-day season with this many degree-days over 10 C
fn season_of(supply: u32) -> Site {
    site_with(vec![json!({
        "seasonGdd": season_at_every_level(1406, supply),
    })])
}

/// In a season of 579 degree-days okra would take 161 days to gather its 600, 6 more than there are.
/// After a cold spring, with 590 in 120 days, it would take 123, 3 too many. Its own 432 come in 88
/// days there, which leave room for an indoor start, and it gets none
#[test]
fn gives_no_dates_to_a_crop_the_season_gate_refuses_on_heat() {
    let short_by = |shortfall_days: f64| CalendarFeasibility::SeasonTooShort {
        shortfall_days,
        reason: SeasonShortfall::Frost,
    };
    let cool = season_of(579);
    let calendar = calendar_for(&okra(), P20, 0.0, &cool);
    assert_eq!(calendar.feasibility, short_by(6.0));
    assert!(calendar.plantings.is_empty());
    assert!(calendar.successions.is_empty());
    assert_eq!(
        calendar.notes,
        [
            CALENDAR_PROVENANCE_NOTE,
            "The heat supply here stretches maturity from the catalog's 60 days to about 161",
            "The season supplies about 579 degree-days (each day's warmth above a base temperature, added up) and this crop needs 600",
        ]
    );
    let sown_early = Crop {
        min_soil_temp_c: 13.0,
        ..okra()
    };
    let refused = after_a_cold_spring(&sown_early, 590);
    assert_eq!(refused.feasibility, short_by(3.0));
    assert!(refused.plantings.is_empty());
    let raised = after_a_cold_spring(&sown_early, 600);
    assert_eq!(kind(&raised.feasibility), "needs-indoor-start");
    // and the same for every crop the calendar dates by itself
    for crop in catalog().iter().filter(|crop| crop.sow_window.is_none()) {
        if !season_gdd_gate(crop, &cool, P20).passed {
            let calendar = calendar_for(crop, P20, 0.0, &cool);
            assert!(calendar.plantings.is_empty(), "{}", crop.id);
        }
    }
}

/// At 620 degree-days, 4 a day, okra's own 432 come in 108 days, and it fits with 20 to spare. A
/// season of 600 is enough too, as the gate has it
#[test]
fn dates_the_same_crop_once_the_season_holds_its_need() {
    let calendar = calendar_for(&okra(), P20, 0.0, &season_of(620));
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 20.0 }
    );
    assert_eq!(
        windows_of(&calendar),
        [(PlantingMethod::DirectSow, 152.0, 172.0)]
    );
    assert_eq!(
        (calendar.harvest.start, calendar.harvest.end),
        (260.0, 280.0)
    );
    assert_eq!(
        calendar.notes,
        [
            CALENDAR_PROVENANCE_NOTE,
            "The heat supply here stretches maturity from the catalog's 60 days to about 108",
        ]
    );
    let enough = calendar_for(&okra(), P20, 0.0, &season_of(600));
    assert_eq!(kind(&enough.feasibility), "fits");
}

/// Garlic goes in in October and comes out the next summer, so it's in the ground through months the
/// frost-free season's heat leaves out. The season gate refuses it on 900 degree-days over 4.4 C in
/// 155 days, and the calendar leaves its own sow window alone. The note on maturity says how long
/// the season's warmth a day stretches it, and no note says the season falls short
#[test]
fn keeps_the_dates_of_a_crop_with_its_own_sow_window_on_a_season_short_of_its_heat() {
    let garlic = need("garlic");
    let window = garlic
        .sow_window
        .as_ref()
        .expect("garlic carries a sow window");
    let cool = site_with(vec![json!({
        "seasonGdd": season_at_every_level(900, 579),
    })]);
    assert!(!season_gdd_gate(garlic, &cool, P20).passed);
    let calendar = calendar_for(garlic, P20, 0.0, &cool);
    assert_eq!(
        windows_of(&calendar),
        [(PlantingMethod::DirectSow, window.earliest, window.latest)]
    );
    assert_eq!(kind(&calendar.feasibility), "fits");
    assert_eq!(
        calendar.notes,
        [
            CALENDAR_PROVENANCE_NOTE,
            "The heat supply here stretches maturity from the catalog's 270 days to about 419",
        ]
    );
}

/// Amherst's saved weather holds 1,534 degree-days over 10 C in its 150 frost-free days at the 20
/// percent level, and 1,625 in 172 days at 50 percent. A crop that needs 800 gathers them in 79 days
/// at the first, under its own 80, and in 85 at the second
#[test]
fn counts_days_to_maturity_in_the_season_at_the_growers_own_frost_risk() {
    let mut crop = need("tomato").clone();
    let thermal = crop
        .thermal
        .as_mut()
        .expect("tomato carries thermal figures");
    thermal.gdd_base_c = 10.0;
    thermal.gdd_to_maturity = 800.0;
    thermal.days_to_maturity = 80.0;
    let mut season = season_at_every_level(2300, 1534);
    season["50"] = json!({ "base4C": 2400, "base10C": 1625 });
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [135, 130, 126, 122, 118],
            [275, 280, 284, 287, 290],
            [140, 150, 158, 165, 172],
        ),
        "seasonGdd": season,
    })]);
    assert_eq!(site_maturity_days(&crop, &site, P20), 80.0);
    assert_eq!(site_maturity_days(&crop, &site, P50), 85.0);
    // garlic is planted in October and ripens in July whatever that risk is. On Bergen's 1,332
    // degree-days over 4.4 C in 153 days its 2,430 take 280, where the 50 percent season's take 298
    let mut season = season_at_every_level(1332, 559);
    season["50"] = json!({ "base4C": 1412, "base10C": 578 });
    let cool = site_with(vec![json!({
        "frost": frost_every_year(
            [117, 112, 108, 104, 98],
            [260, 265, 267, 269, 271],
            [143, 153, 159, 165, 173],
        ),
        "seasonGdd": season,
    })]);
    assert_eq!(site_maturity_days(need("garlic"), &cool, P20), 280.0);
    assert_eq!(site_maturity_days(need("garlic"), &cool, P50), 280.0);
}

/// Okra needs 600 over 10 C, and this season holds 579 at the 20 percent level and 620 at 50
#[test]
fn holds_a_crop_to_the_heat_of_the_season_at_the_growers_own_frost_risk() {
    let mut season = season_at_every_level(1406, 579);
    season["10"] = json!({ "base4C": 1406, "base10C": 540 });
    season["50"] = json!({ "base4C": 1406, "base10C": 620 });
    let site = site_with(vec![json!({ "seasonGdd": season })]);
    let refused = calendar_for(&okra(), P10, 0.0, &site);
    let note = refused.notes.last().expect("the refusal is explained");
    assert!(note.contains("about 540 degree-days"), "{note}");
    assert_eq!(
        kind(&calendar_for(&okra(), P20, 0.0, &site).feasibility),
        "season-too-short"
    );
    assert_eq!(
        kind(&calendar_for(&okra(), P50, 0.0, &site).feasibility),
        "fits"
    );
    // a season too short for the crop's days says what it holds at that risk as well
    let mut season = season_at_every_level(900, 40);
    season["50"] = json!({ "base4C": 900, "base10C": 60 });
    let short = site_with(vec![json!({
        "frost": frost_every_year([150; 5], [170; 5], [20; 5]),
        "seasonGdd": season,
    })]);
    let calendar = calendar_for(&okra(), P50, 0.0, &short);
    let note = calendar.notes.last().expect("the shortfall is explained");
    assert!(note.contains("about 60 degree-days"), "{note}");
}

#[test]
fn closes_the_window_under_a_bed_that_never_reaches_the_crop_minimum() {
    let crop = need("tomato");
    let site = site_fixture();
    let open = calendar_for(crop, P20, 0.0, &site);
    let shaded = calendar_for(crop, P20, 0.85, &site);
    assert_ne!(kind(&open.feasibility), "light-limited");
    assert_eq!(kind(&shaded.feasibility), "light-limited");
    if let CalendarFeasibility::LightLimited { month } = shaded.feasibility {
        assert!((1..=12).contains(&month));
    }
    assert!(shaded.plantings.is_empty());
}

#[test]
fn narrows_a_partly_shaded_bed_to_the_months_that_clear_the_minimum() {
    let crop = Crop {
        window: GrowingWindow {
            start_month: 3,
            end_month: 10,
        },
        ..need("lettuce-leaf").clone()
    };
    let site = site_fixture();
    let light = BedLight {
        // only June to August clear the 6 mol/m2/d leafy-green minimum in this bed
        monthly_mean_dli_mol_m2_day: [
            1.0, 1.0, 2.0, 3.0, 4.0, 14.0, 16.0, 15.0, 4.0, 2.0, 1.0, 1.0,
        ],
        ..bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0))
    };
    assert_eq!(
        adequate_light_window(&crop, &site, &light),
        Some(LightWindow {
            first_month: 6,
            last_month: 8,
        })
    );
    let calendar = crop_calendar(&crop, &site, &light, P20);
    let basis = &calendar.plantings[0].basis;
    assert_eq!(kind(basis), "light-window");
    let month = match basis {
        CalendarBasis::LightWindow {
            first_adequate_month,
        } => *first_adequate_month,
        _ => 0,
    };
    assert_eq!(month, 6);
    assert_eq!(sow_day(&calendar), 152.0);
}

/// The lit months follow the light at the crop's own height: bright on the ground all year, and on
/// the plane under its top only June to August
#[test]
fn dates_a_crop_on_the_light_at_its_own_height() {
    let mut crop = need("lettuce-leaf").clone();
    crop.window = GrowingWindow {
        start_month: 3,
        end_month: 10,
    };
    crop.footprint.height_m.typical_m = 1.0;
    let above = |monthly: [f64; 12]| BedLight {
        raised_height_m: 0.0,
        monthly_mean_dli_mol_m2_day: [16.0; 12],
        at_heights: vec![BedLightAtHeight {
            height_m: 0.5,
            monthly_mean_dli_mol_m2_day: monthly,
            monthly_baked_mean_dli_mol_m2_day: monthly,
        }],
        ..bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0))
    };
    let summer = above([
        1.0, 1.0, 2.0, 3.0, 4.0, 14.0, 16.0, 15.0, 4.0, 2.0, 1.0, 1.0,
    ]);
    let calendar = crop_calendar(&crop, &site_fixture(), &summer, P20);
    assert_eq!(
        calendar.plantings[0].basis,
        CalendarBasis::LightWindow {
            first_adequate_month: 6
        }
    );
    assert_eq!(sow_day(&calendar), 152.0);
    // the frost-free calendar reads the same light
    let pune = frost_free_site_fixture(json!({}));
    let calendar = crop_calendar(&crop, &pune, &above([1.0; 12]), P20);
    assert_eq!(kind(&calendar.feasibility), "light-limited");
}

/// Apple now carries an extension harvest calendar (`perennialHarvest`), so its own harvest is no
/// longer the catalog window: see the `perennial harvest dating` cases below for the dates a crop
/// with and without that figure get
#[test]
fn gives_a_perennial_a_planting_window_and_no_invented_maturity_date() {
    let crop = need("apple");
    let calendar = default_calendar(crop);
    assert!(crop.thermal.is_none());
    assert_eq!(kind(&calendar.feasibility), "no-thermal-data");
    assert_eq!(
        calendar.plantings.first().map(|planting| planting.method),
        Some(PlantingMethod::TransplantOut)
    );
    assert_eq!(kind(&calendar.harvest.basis), "harvest-calendar");
}

/// Dated from the spring floor, Brussels sprouts would be transplanted on April 3 and harvested in
/// the July heat, where every Extension sheet for the northeast sows them in late May for October.
/// A `fallHarvest` crop is dated from the autumn end: the one sowing is the latest that finishes by
/// the first fall freeze, and the harvest runs up to it
#[test]
fn dates_a_fall_harvest_crop_from_the_first_fall_freeze_and_offers_no_spring_sowing() {
    let sprouts = need("brussels-sprouts");
    assert!(sprouts.fall_harvest);
    let calendar = default_calendar(sprouts);
    let anchors = season_anchors(&site_fixture(), P20);
    assert_eq!(kind(&calendar.feasibility), "fits");
    let transplant =
        planting_of(&calendar, PlantingMethod::TransplantOut).expect("no transplant window");
    // one sowing, with no separate spring and autumn ones
    assert_eq!(
        calendar
            .plantings
            .iter()
            .filter(|planting| planting.method != PlantingMethod::StartIndoors)
            .count(),
        1
    );
    // late spring at the earliest, and the harvest closes at the frost
    assert!(forward_days(anchors.last_spring_freeze, transplant.recommended) > 30.0);
    assert_eq!(calendar.harvest.end, anchors.first_fall_freeze);
    assert_eq!(kind(&transplant.basis), "days-to-maturity");
    // the crop that is not a fall crop keeps its spring floor
    let spring = default_calendar(&Crop {
        fall_harvest: false,
        ..sprouts.clone()
    });
    assert!(sow_day(&spring) - anchors.last_spring_freeze < 30.0);
}

#[test]
fn sows_garlic_in_october_for_a_site_whose_first_fall_freeze_falls_in_late_october() {
    let garlic = need("garlic");
    let late_october_frost = site_with(vec![json!({
        "frost": frost_every_year(
            [130, 125, 120, 115, 110],
            [295, 301, 305, 309, 313],
            [165, 176, 185, 194, 203],
        ),
    })]);
    let calendar = calendar_for(garlic, P20, 0.0, &late_october_frost);
    assert_eq!(kind(&calendar.feasibility), "fits");
    assert!(!calendar
        .plantings
        .iter()
        .any(|planting| planting.method == PlantingMethod::StartIndoors));
    let day = sow_day(&calendar);
    // October: day 274 is the 1st, day 304 the 31st
    assert!((274.0..=304.0).contains(&day));
    // a clove sown in autumn is lifted the following summer
    assert!(forward_days(day, calendar.harvest.start) > 200.0);
}

// perennial harvest dating
//
// 64 perennials carry a figure from an extension harvest calendar, each read against the source
// region's own median last spring freeze and median frost-free season, so the harvest sits on the
// site's median season whatever frost risk the grower sets. The rest keep the catalog growing
// window

/// The crop's after-last-freeze pair, or the test file's failure where it lost the figure
fn after_last_freeze(crop: &Crop) -> (f64, f64) {
    match crop.perennial_harvest {
        Some(PerennialHarvest::AfterLastFreeze {
            after_freeze_days,
            source_season_days,
            ..
        }) => (after_freeze_days, source_season_days),
        _ => panic!("fixture crop lost its after-last-freeze harvest override"),
    }
}

#[test]
fn starts_an_after_last_freeze_crops_harvest_at_the_same_share_of_the_median_season_the_source_holds_of_its_own(
) {
    let strawberry = need("strawberry");
    let (after_freeze_days, source_season_days) = after_last_freeze(strawberry);
    let median = season_anchors(&site_fixture(), P50);
    let calendar = default_calendar(strawberry);
    let expected_offset =
        math_round((after_freeze_days * median.frost_free_days) / source_season_days);
    assert_eq!(
        forward_days(median.last_spring_freeze, calendar.harvest.start),
        expected_offset
    );
    assert_eq!(
        forward_days(calendar.harvest.start, calendar.harvest.end),
        strawberry.harvest_duration_days
    );
    assert_eq!(
        calendar.harvest.basis,
        CalendarBasis::HarvestCalendar {
            after_freeze_days: Some(after_freeze_days),
            source_season_days: Some(source_season_days),
            percentile: P50,
            frost_free: None,
        }
    );
    // the frost-risk setting moves planting and leaves the ripening alone
    assert_eq!(
        calendar_for(strawberry, P10, 0.0, &site_fixture()).harvest,
        calendar.harvest
    );
}

/// Apple's source picks 89 of its own 212 day season off the freeze, a 42% share. A garden season
/// a world away from Oregon's should still start the picking at that same share of its own season,
/// whether that season runs short or long, so this checks the same crop at two sites whose median
/// seasons differ by nearly twice
#[test]
fn places_the_harvest_start_at_the_same_share_of_the_season_at_two_sites_whose_season_lengths_differ(
) {
    let apple = need("apple");
    let (after_freeze_days, source_season_days) = after_last_freeze(apple);

    let short_season_site = site_fixture();
    let long_season_site = site_with(vec![json!({
        "frost": frost_every_year(
            [30, 25, 20, 18, 15],
            [325, 330, 335, 340, 345],
            [295, 305, 315, 322, 330],
        ),
    })]);

    let short_median = season_anchors(&short_season_site, P50);
    let long_median = season_anchors(&long_season_site, P50);
    assert!(long_median.frost_free_days > short_median.frost_free_days * 1.5);

    let short_calendar = calendar_for(apple, P20, 0.0, &short_season_site);
    let long_calendar = calendar_for(apple, P20, 0.0, &long_season_site);
    let short_offset = forward_days(
        short_median.last_spring_freeze,
        short_calendar.harvest.start,
    );
    let long_offset = forward_days(long_median.last_spring_freeze, long_calendar.harvest.start);

    assert_eq!(
        short_offset,
        math_round((after_freeze_days * short_median.frost_free_days) / source_season_days)
    );
    assert_eq!(
        long_offset,
        math_round((after_freeze_days * long_median.frost_free_days) / source_season_days)
    );
    // the same share of each season, within the rounding a whole day introduces
    assert!(
        (short_offset / short_median.frost_free_days - long_offset / long_median.frost_free_days)
            .abs()
            < 0.01
    );
}

/// Horseradish is dug 185 days off the freeze against a source season of 178, 7 days past the
/// source's own fall freeze: the ground there has started freezing by the time it's dug, so that
/// excess counts on from the site's own fall freeze unscaled, the same 7 days wherever it's grown
#[test]
fn places_horseradish_whose_source_count_runs_past_its_own_season_that_many_days_after_the_median_first_fall_freeze(
) {
    let horseradish = need("horseradish");
    let (after_freeze_days, source_season_days) = after_last_freeze(horseradish);
    assert!(after_freeze_days > source_season_days);
    let median = season_anchors(&site_fixture(), P50);
    let calendar = default_calendar(horseradish);
    assert_eq!(
        forward_days(median.first_fall_freeze, calendar.harvest.start),
        after_freeze_days - source_season_days
    );
    assert_eq!(
        forward_days(calendar.harvest.start, calendar.harvest.end),
        horseradish.harvest_duration_days
    );
}

#[test]
fn runs_a_whole_season_crop_from_the_median_last_spring_freeze_to_the_median_first_fall_freeze() {
    let thyme = need("thyme");
    assert_eq!(
        thyme.perennial_harvest.as_ref().map(kind).as_deref(),
        Some("whole-season")
    );
    let median = season_anchors(&site_fixture(), P50);
    let calendar = default_calendar(thyme);
    assert_eq!(calendar.harvest.start, median.last_spring_freeze);
    assert_eq!(calendar.harvest.end, median.first_fall_freeze);
    assert_eq!(
        calendar.harvest.basis,
        CalendarBasis::HarvestCalendar {
            after_freeze_days: None,
            source_season_days: None,
            percentile: P50,
            frost_free: None,
        }
    );
}

#[test]
fn keeps_the_catalog_window_for_a_perennial_with_no_extension_harvest_calendar() {
    let oregano = need("oregano");
    assert!(oregano.perennial_harvest.is_none());
    let calendar = default_calendar(oregano);
    assert_eq!(kind(&calendar.harvest.basis), "catalog-window");
}

// a site with no frost in the record
//
// Pune: no frost in the thirty-year record. Read as a frost on January 1 and another on 31
// December, the sentinel pair the curve answers with would make every annual measured from it
// `season-too-short`, and "Plant every bed" would plant nothing. With no frost there is nothing to
// offset from: every date is a soil-temperature date

/// `at(crop, rsr)`: the crop at Pune, under Pune's own sky, at the 20 percent level
fn at_pune(crop: &Crop, rsr: f64) -> CropCalendar {
    let pune = frost_free_site_fixture(json!({}));
    crop_calendar(crop, &pune, &own_light(&pune, rsr), P20)
}

#[test]
fn anchors_the_season_on_the_coldest_point_of_the_year_and_spans_the_whole_of_it() {
    let anchors = season_anchors(&frost_free_site_fixture(json!({})), P20);
    assert!(anchors.frost_free);
    assert_eq!(anchors.frost_years, 0);
    assert_eq!(anchors.frost_free_days, 365.0);
    assert_eq!(anchors.last_spring_freeze, anchors.origin);
    assert_eq!(anchors.first_fall_freeze, anchors.origin);
}

#[test]
fn dates_a_tender_crop_by_soil_temperature_alone_on_the_run_below_its_heat_cutoff() {
    let tomato = need("tomato");
    let calendar = at_pune(tomato, 0.0);
    assert_eq!(kind(&calendar.feasibility), "fits");
    assert!(calendar
        .plantings
        .iter()
        .all(|planting| kind(&planting.basis) != "frost-offset"));
    let out = planting_of(&calendar, PlantingMethod::TransplantOut).expect("no transplant window");
    assert_eq!(
        out.basis,
        CalendarBasis::SoilTemperature {
            min_soil_temp_c: 13.0,
            frost_free: Some(true),
            rains: None,
        }
    );
    // the warm archetype's 30 C cutoff rules out mid April to mid May, so the run opens in May
    assert_eq!(out.recommended, 136.0);
    assert!(forward_days(out.earliest, out.latest) > 200.0);
    // the raising period ahead of it, on the same basis
    assert_eq!(calendar.plantings[0].method, PlantingMethod::StartIndoors);
    assert_eq!(
        forward_days(calendar.plantings[0].recommended, out.recommended),
        indoor_raising_days(tomato.dli_class)
    );
    // no frost cuts the harvest short
    assert_eq!(
        forward_days(calendar.harvest.start, calendar.harvest.end),
        tomato.harvest_duration_days
    );
    assert!(
        forward_days(out.recommended, calendar.harvest.start)
            >= tomato
                .thermal
                .map_or(0.0, |thermal| thermal.days_to_maturity)
    );
}

/// Soybean needs 1,400 degree-days over 10 C, its figures written out here so a change to the
/// catalog leaves this be. At an even 14 C the monthly means give it 4 a day, so it's ready in 350
/// days. The season gate reads the weather year's own heat, and 1,387 is 5% under what the means
/// add up to: at that rate the 1,400 take 369 days, 4 more than a year. Where the year holds the
/// need, the dates are the means' own
#[test]
fn gives_no_dates_without_frost_to_a_crop_the_season_gate_refuses_on_heat() {
    let mut soybean = need("soybean").clone();
    let thermal = soybean
        .thermal
        .as_mut()
        .expect("soybean carries thermal figures");
    thermal.gdd_base_c = 10.0;
    thermal.gdd_to_maturity = 1400.0;
    thermal.days_to_maturity = 140.0;
    let year_of = |supply: u32| {
        frost_free_site_fixture(json!({
            "normals": pune_normals_with(json!({
                "monthlyMeanTempC": vec![14; 12],
                "monthlyPrecipMm": vec![60; 12],
            })),
            "seasonGdd": season_at_every_level(3329, supply),
        }))
    };
    let at = |crop: &Crop, site: &Site| crop_calendar(crop, site, &own_light(site, 0.0), P20);
    let cool = year_of(1387);
    let refused = at(&soybean, &cool);
    assert_eq!(
        refused.feasibility,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: 4.0,
            reason: SeasonShortfall::Warmth,
        }
    );
    assert!(refused.plantings.is_empty());
    assert!(refused.successions.is_empty());
    assert_eq!(
        refused.notes,
        [
            FROST_FREE_NOTE,
            "The heat supply here stretches maturity from the catalog's 140 days to about 369",
            "The season supplies about 1387 degree-days (each day's warmth above a base temperature, added up) and this crop needs 1400",
        ]
    );
    for crop in catalog().iter().filter(|crop| crop.sow_window.is_none()) {
        if !season_gdd_gate(crop, &cool, P20).passed {
            assert!(at(crop, &cool).plantings.is_empty(), "{}", crop.id);
        }
    }
    let dated = at(&soybean, &year_of(1400));
    assert_eq!(kind(&dated.feasibility), "fits");
    assert_eq!(
        windows_of(&dated),
        [(PlantingMethod::DirectSow, 1.0, 365.0)]
    );
    assert_eq!(dated.harvest.start, 351.0);
}

#[test]
fn sows_a_crop_the_whole_year_suits_at_the_start_of_the_wet_season_pune_names() {
    let calendar = at_pune(need("lettuce-leaf"), 0.0);
    let window = calendar.plantings.first().expect("no sowing window");
    // Pune names a wet season, June to October, so the year-round window starts there, on 1
    // June, day 152. Without it the start would be the coldest month, December 1, day 335
    assert_eq!(window.recommended, 152.0);
    assert_eq!(window.earliest, 152.0);
    assert_eq!(window.latest, 151.0);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 364.0 }
    );
    assert!(calendar.successions.len() > 20);
    assert!(has_note(
        &calendar,
        "The rains here fall mostly in June to October, and the sowing dates start with them"
    ));
    assert_eq!(
        window.basis,
        CalendarBasis::SoilTemperature {
            min_soil_temp_c: 5.0,
            frost_free: Some(true),
            rains: Some(true),
        }
    );
}

#[test]
fn gives_a_perennial_a_dated_window_in_place_of_no_thermal_data() {
    let calendar = at_pune(need("moringa"), 0.0);
    assert_eq!(kind(&calendar.feasibility), "fits");
    assert_eq!(calendar.plantings[0].method, PlantingMethod::TransplantOut);
    assert_eq!(kind(&calendar.plantings[0].basis), "soil-temperature");
    assert_eq!(kind(&calendar.harvest.basis), "catalog-window");
}

#[test]
fn closes_the_window_on_a_bed_too_dark_for_the_crop_as_a_light_limit() {
    assert_eq!(
        kind(&at_pune(need("tomato"), 0.6).feasibility),
        "light-limited"
    );
}

#[test]
fn says_how_the_dates_were_made_and_that_the_rains_arent_modeled() {
    let calendar = at_pune(need("tomato"), 0.0);
    assert!(has_note(&calendar, FROST_FREE_NOTE));
    assert!(!has_note(&calendar, CALENDAR_PROVENANCE_NOTE));
    // Pune's October also sits above its monthly mean, so the named run runs through it
    assert!(has_note(
        &calendar,
        "The rains here fall mostly in June to October. This calendar doesn't model them, so sow with the rains as local practice says"
    ));
    // Amherst's rain is even through the year, so it gets no such sentence
    assert_eq!(
        wet_season_note(&site_fixture().normals.monthly_precip_mm),
        None
    );
}

#[test]
fn gives_every_crop_in_the_catalog_a_window_in_a_bright_bed() {
    let pune = frost_free_site_fixture(json!({}));
    let light = own_light(&pune, 0.0);
    let barren: Vec<&str> = catalog()
        .iter()
        .filter(|crop| crop_calendar(crop, &pune, &light, P20).plantings.is_empty())
        .map(|crop| crop.id.as_str())
        .collect();
    assert_eq!(barren, Vec::<&str>::new());
}

// wetSeasonNote
//
// Nairobi has two rainy seasons, long rains March to May and short rains October/November to
// December, and a rule keyed to the single wettest run of months would never name the second one

#[test]
fn names_both_of_a_bimodal_climates_rainy_seasons_in_calendar_order() {
    assert_eq!(
        wet_season_note(&[
            50.0, 40.0, 90.0, 200.0, 150.0, 30.0, 15.0, 20.0, 25.0, 50.0, 150.0, 90.0,
        ])
        .as_deref(),
        Some("The rains here fall mostly in March to May and November to December. This calendar doesn't model them, so sow with the rains as local practice says")
    );
}

#[test]
fn names_no_season_where_the_months_above_the_mean_hold_under_70_percent_of_the_rain() {
    // seven months above the mean, holding 68% of the year's rain: too diffuse to call a season
    assert_eq!(
        wet_season_note(&[90.0, 90.0, 90.0, 90.0, 90.0, 90.0, 90.0, 60.0, 60.0, 60.0, 60.0, 60.0]),
        None
    );
}

// a frost-free site whose year-round window follows the rains
//
// A frost-free site's year-round window starts on the coldest month by default, which for Nairobi
// is July, deep in its cool dry season, while its rains fall mostly March to May and November to
// December. Where a wet season is named, the window starts there instead, at the wetter of the
// two, watered or not: the coolest safe day the soil offers is worth less than the day the rains
// actually start

/// `nairobiLike()`: Pune with two rainy seasons
fn nairobi_like() -> Site {
    frost_free_site_fixture(json!({
        "normals": pune_normals_with(json!({
            "monthlyPrecipMm": [20, 20, 120, 200, 150, 20, 10, 10, 15, 20, 90, 65],
        })),
    }))
}

#[test]
fn starts_the_field_window_on_march_1_the_wetter_of_two_named_rainy_seasons_and_still_spans_the_year(
) {
    let site = nairobi_like();
    assert_eq!(
        wet_season_note(&site.normals.monthly_precip_mm).as_deref(),
        Some("The rains here fall mostly in March to May and November to December. This calendar doesn't model them, so sow with the rains as local practice says")
    );
    let calendar = crop_calendar(need("lettuce-leaf"), &site, &own_light(&site, 0.0), P20);
    let window = calendar.plantings.first().expect("no sowing window");
    // March 1 is day 60
    assert_eq!(window.recommended, 60.0);
    assert_eq!(window.earliest, 60.0);
    assert_eq!(window.latest, 59.0);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 364.0 }
    );
    assert!(has_note(
        &calendar,
        "The rains here fall mostly in March to May and November to December, and the sowing dates start with the March to May rains, the wettest of them"
    ));
    assert_eq!(
        window.basis,
        CalendarBasis::SoilTemperature {
            min_soil_temp_c: 5.0,
            frost_free: Some(true),
            rains: Some(true),
        }
    );
}

#[test]
fn keeps_the_coldest_month_start_where_a_frost_free_site_names_no_wet_season() {
    let even = [60.0; 12];
    let site = frost_free_site_fixture(json!({
        "normals": pune_normals_with(json!({ "monthlyPrecipMm": even })),
    }));
    assert_eq!(wet_season_note(&site.normals.monthly_precip_mm), None);
    let calendar = crop_calendar(need("lettuce-leaf"), &site, &own_light(&site, 0.0), P20);
    let window = calendar.plantings.first().expect("no sowing window");
    // December is the coldest month at Pune, and December 1 is day 335
    assert_eq!(window.recommended, 335.0);
    assert!(!calendar
        .notes
        .iter()
        .any(|note| note.contains("sowing dates start with")));
    assert_eq!(
        window.basis,
        CalendarBasis::SoilTemperature {
            min_soil_temp_c: 5.0,
            frost_free: Some(true),
            rains: None,
        }
    );
}

// a southern site with frost in some years
//
// Melbourne: light frosts in six years of thirty, so the safest setting names a real pair that
// wraps the year end and the usual setting names none. Read as a July 1 frost, the sentinel pair
// would refuse tomato `season-too-short` there, since a maturity stretched over the whole-year heat
// supply could never beat it

const MELBOURNE_MEANS: [f64; 12] = [
    20.0, 20.0, 18.0, 15.0, 12.0, 10.0, 9.0, 10.0, 12.0, 14.0, 17.0, 19.0,
];
const MELBOURNE_OPEN_SKY: [f64; 12] = [
    40.0, 36.0, 28.0, 20.0, 14.0, 11.0, 12.0, 16.0, 22.0, 30.0, 36.0, 40.0,
];

/// The block's `melbourne`. Its frost curve is `frostExceedanceCurve(dailyMinimaFixture(12, 8,
/// true, 6, 5), 0, true)` from `src/data/agronomy.ts`, which has no Rust port, worked through by
/// hand and by a scratch script. The six years whose swing is 13 C reach 0 C or below from day 181
/// to day 226, and the other twenty-four never do and keep the southern sentinel pair, day 183 and
/// day 182. So the 10 percent level reads the frosted pair, 320 days apart, and every other level
/// reads the sentinels and no frost
fn melbourne() -> Site {
    site_with(vec![json!({
        "location": location(-37.8, 145.0),
        "frost": [{
            "thresholdC": 0,
            "lastSpringFreeze": by_percentile([226, 183, 183, 183, 183]),
            "firstFallFreeze": by_percentile([181, 182, 182, 182, 182]),
            "frostFreeDays": by_percentile([320, 365, 365, 365, 365]),
            "frostFree": { "10": false, "20": true, "30": true, "40": true, "50": true },
            "frostYears": 6,
        }],
        "normals": normals_with(json!({
            "monthlyMeanTempC": MELBOURNE_MEANS,
            "monthlyMeanDliMolM2Day": MELBOURNE_OPEN_SKY,
        })),
        "seasonGdd": season_at_every_level(3400, 1700),
    })])
}

#[test]
fn measures_a_real_wrapped_pair_forward_across_the_year_end() {
    let site = melbourne();
    let anchors = season_anchors(&site, P10);
    assert!(!anchors.frost_free);
    assert!(anchors.last_spring_freeze > anchors.first_fall_freeze);
    assert_eq!(
        anchors.frost_free_days,
        forward_days(anchors.last_spring_freeze, anchors.first_fall_freeze)
    );
    assert!(anchors.frost_free_days > 300.0);
    let light = bed_light_fixture("bed-a", 0.0, MELBOURNE_OPEN_SKY);
    let calendar = crop_calendar(need("tomato"), &site, &light, P10);
    assert_eq!(kind(&calendar.feasibility), "fits");
    let out = planting_of(&calendar, PlantingMethod::TransplantOut);
    // spring, south of the equator: September 1 is day 244 and November 30 day 334
    let day = out.map_or(f64::NAN, |planting| planting.recommended);
    assert!((244.0..=334.0).contains(&day));
}

#[test]
fn gives_tomato_a_spring_soil_temperature_window_at_the_setting_that_names_no_frost() {
    let site = melbourne();
    let anchors = season_anchors(&site, P20);
    assert!(anchors.frost_free);
    assert_eq!(anchors.frost_years, 6);
    let light = bed_light_fixture("bed-a", 0.0, MELBOURNE_OPEN_SKY);
    let calendar = crop_calendar(need("tomato"), &site, &light, P20);
    assert_eq!(kind(&calendar.feasibility), "fits");
    let out = planting_of(&calendar, PlantingMethod::TransplantOut).expect("no transplant window");
    assert_eq!(kind(&out.basis), "soil-temperature");
    assert!((244.0..=334.0).contains(&out.recommended));
    assert!(forward_days(out.recommended, calendar.harvest.start) < 150.0);
}

// successions and harvest

#[test]
fn spaces_sowings_at_the_catalog_interval_while_the_last_still_beats_the_frost() {
    let crop = need("lettuce-leaf");
    let calendar = default_calendar(crop);
    let interval = crop.succession_interval_days.unwrap_or(0.0);
    assert!(interval > 0.0);
    assert!(calendar.successions.len() > 1);
    for pair in calendar.successions.windows(2) {
        assert_eq!(forward_days(pair[0], pair[1]), interval);
    }
    let anchors = season_anchors(&site_fixture(), P20);
    let last = calendar.successions.last().copied().unwrap_or(0.0);
    let field_days = backed_off_days(&calendar.harvest.basis);
    assert!(forward_days(last, anchors.first_fall_freeze) >= field_days);
}

#[test]
fn returns_no_succession_schedule_for_a_crop_that_has_no_interval() {
    let crop = need("tomato");
    assert!(crop.succession_interval_days.is_none());
    assert!(succession_days(crop, 100.0, 200.0).is_empty());
}

#[test]
fn cuts_a_tender_harvest_at_the_first_autumn_freeze() {
    let calendar = default_calendar(need("tomato"));
    let anchors = season_anchors(&site_fixture(), P20);
    assert!(
        forward_days(calendar.harvest.start, calendar.harvest.end)
            <= forward_days(calendar.harvest.start, anchors.first_fall_freeze)
    );
}

// a short-day crop
//
// Winged bean flowers once days are shorter than 12.75 hours and gives a first pod 70.5 days after
// that (Decision Record 29). Its harvest is the later of that date and its days to maturity, both
// counted from its sowing. Dated by maturity alone, a June 1 sowing at Phoenix was picked from
// August 29, days before the days there first dropped under 12.75 hours on September 2

/// The test file's `miamiLocation`
fn miami_location() -> Value {
    location(25.76, -80.19)
}

#[test]
fn is_picked_from_the_first_short_days_at_a_site_with_frost_that_the_gate_admits() {
    let bean = need("winged-bean");
    let phoenix = hot_desert_site_fixture();
    assert!(photoperiod_gate(bean, &phoenix, P50).passed);
    let calendar = crop_calendar(bean, &phoenix, &own_light(&phoenix, 0.0), P50);
    // sown June 1 (day 152), the days first drop under 12.75 hours on September 2 (day 245), and
    // 70.5 days on is day 315.5, which rounds to November 12. The 77 days to maturity said day 229
    assert_eq!(sow_day(&calendar), 152.0);
    assert_eq!(calendar.harvest.start, 316.0);
    // the first fall freeze at the 50 percent level, day 334, ends the 45 days of picking early
    assert_eq!(calendar.harvest.end, 334.0);
    assert_eq!(
        calendar.harvest.basis,
        CalendarBasis::DayLength {
            critical_hours: 12.75,
            short_from: 245.0,
            to_harvest_days: 70.5,
            maturity_days: 77.0,
            latitude_deg: 33.45,
            dated_by: DatedBy::ShortDays,
        }
    );
    assert_eq!(
        citations_for(&calendar.harvest.basis, bean, WeatherSourceId::OpenMeteo),
        [
            "tribhuvan2026-winged-bean-photoperiod",
            "nakamura1989-winged-bean-okinawa",
        ]
    );
    // a crop with no day-length figures has none to cite
    assert!(citations_for(
        &calendar.harvest.basis,
        need("tomato"),
        WeatherSourceId::OpenMeteo
    )
    .is_empty());
}

#[test]
fn waits_for_the_run_of_short_days_that_a_summer_sowing_meets_at_a_frost_free_site() {
    let bean = need("winged-bean");
    let miami = frost_free_site_fixture(json!({ "location": miami_location() }));
    let calendar = crop_calendar(bean, &miami, &own_light(&miami, 0.0), P50);
    // the rains name June 1 (day 152) and the run of days under 12.75 hours starts on August 24
    // (day 236), so the pod comes 84 + 70.5 days after the sowing, on day 306.5. No frost cuts the
    // 45 days of picking
    assert_eq!(sow_day(&calendar), 152.0);
    assert_eq!(calendar.harvest.start, 307.0);
    assert_eq!(calendar.harvest.end, 352.0);
    assert_eq!(
        calendar.harvest.basis,
        CalendarBasis::DayLength {
            critical_hours: 12.75,
            short_from: 236.0,
            to_harvest_days: 70.5,
            maturity_days: 85.0,
            latitude_deg: 25.76,
            dated_by: DatedBy::ShortDays,
        }
    );
}

#[test]
fn counts_from_the_sowing_when_it_falls_inside_a_run_that_lasts() {
    let bean = need("winged-bean");
    // rain even through the year puts the sowing on the coldest month's first day, December 1
    // (day 335), with 141 days of the run left. The 112 days to maturity here outlast the 70.5
    let even = [60.0; 12];
    let miami = frost_free_site_fixture(json!({
        "location": miami_location(),
        "normals": pune_normals_with(json!({ "monthlyPrecipMm": even })),
    }));
    let calendar = crop_calendar(bean, &miami, &own_light(&miami, 0.0), P50);
    assert_eq!(sow_day(&calendar), 335.0);
    assert_eq!(calendar.harvest.start, 82.0);
    assert_eq!(calendar.harvest.end, 127.0);
    // `toMatchObject`, which reads the four fields it names
    assert_eq!(kind(&calendar.harvest.basis), "day-length");
    let CalendarBasis::DayLength {
        short_from,
        maturity_days,
        dated_by,
        ..
    } = calendar.harvest.basis
    else {
        panic!("the harvest isn't dated by day length");
    };
    assert_eq!(short_from, 335.0);
    assert_eq!(maturity_days, 112.0);
    assert_eq!(dated_by, DatedBy::Maturity);
}

#[test]
fn takes_the_later_of_the_days_to_maturity_and_the_days_to_a_pod_from_the_first_run() {
    let bean = need("winged-bean");
    let lag = |lag_days: f64, short_from: f64| {
        Some(ShortDayLag {
            lag_days,
            short_from,
        })
    };
    // a June 1 sowing waits 84 days for the run that starts on day 236, then 70.5 more
    assert_eq!(
        short_day_harvest_lag(bean, 25.76, 152.0, 85.0),
        lag(154.5, 236.0)
    );
    // a sowing inside the run counts from itself, and 85 days to maturity outlast 70.5 but 60 don't
    assert_eq!(
        short_day_harvest_lag(bean, 25.76, 300.0, 85.0),
        lag(85.0, 300.0)
    );
    assert_eq!(
        short_day_harvest_lag(bean, 25.76, 300.0, 60.0),
        lag(70.5, 300.0)
    );
    // day 40 has 71 days of the run left and counts from itself, day 41 has 70 and waits for August
    assert_eq!(
        short_day_harvest_lag(bean, 25.76, 40.0, 85.0),
        lag(85.0, 40.0)
    );
    assert_eq!(
        short_day_harvest_lag(bean, 25.76, 41.0, 85.0),
        lag(265.5, 236.0)
    );
}

#[test]
fn has_no_lag_for_a_crop_with_no_day_length_figures_or_a_site_with_no_run_long_enough() {
    assert_eq!(
        short_day_harvest_lag(need("tomato"), 25.76, 152.0, 85.0),
        None
    );
    let bean = need("winged-bean");
    let trigger = bean
        .photoperiod
        .clone()
        .expect("winged bean carries no day-length figures");
    // the run at 25.76 N is 240 days long
    let too_long = Crop {
        photoperiod: Some(PhotoperiodTrigger {
            to_harvest_days: 241.0,
            ..trigger
        }),
        ..bean.clone()
    };
    assert_eq!(short_day_harvest_lag(&too_long, 25.76, 152.0, 85.0), None);
}

#[test]
fn gets_no_windows_where_the_days_shorten_too_late_for_a_harvest_before_the_freeze() {
    let bean = need("winged-bean");
    let site = site_fixture();
    let calendar = default_calendar(bean);
    assert!(calendar.plantings.is_empty());
    // the pod comes on day 322 (Nov 18, 71 days after the days shorten on Sep 8) and the first
    // fall freeze at the 20 percent level is day 280, so the harvest lands 42 days late
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: 42.0,
            reason: SeasonShortfall::DayLength,
        }
    );
    let last = calendar.notes.last().map(String::as_str);
    let gate = photoperiod_gate(bean, &site, P20);
    assert_eq!(
        last,
        gate.limiting
            .as_ref()
            .map(|factor| factor.explanation.as_str())
    );
    assert!(last.is_some_and(|note| note.contains("Sep 8")));
    // the freeze is day 275 to 295 from the 10 to the 50 percent level
    let shortfalls: Vec<CalendarFeasibility> = PERCENTILES
        .iter()
        .map(|&percentile| calendar_for(bean, percentile, 0.0, &site).feasibility)
        .collect();
    let expected: Vec<CalendarFeasibility> = [47.0, 42.0, 37.0, 32.0, 27.0]
        .map(|shortfall_days| CalendarFeasibility::SeasonTooShort {
            shortfall_days,
            reason: SeasonShortfall::DayLength,
        })
        .to_vec();
    assert_eq!(shortfalls, expected);
}

#[test]
fn measures_how_late_the_harvest_lands_forward_from_the_sowing_across_the_new_year() {
    let bean = need("winged-bean");
    let open_sky = [
        40.0, 36.0, 28.0, 20.0, 14.0, 11.0, 12.0, 16.0, 22.0, 30.0, 36.0, 40.0,
    ];
    let southern = site_with(vec![json!({
        "location": location(-37.8, 145.0),
        "frost": frost_every_year(
            [288, 283, 278, 273, 268],
            [100, 105, 110, 115, 120],
            [177, 187, 197, 207, 217],
        ),
        "normals": normals_with(json!({
            "monthlyMeanTempC": [24, 23, 21, 17, 13, 10, 9, 10, 12, 15, 18, 22],
            "monthlyMeanDliMolM2Day": open_sky,
        })),
        "seasonGdd": season_at_every_level(5000, 3400),
    })]);
    let light = bed_light_fixture("bed-a", 0.0, open_sky);
    // the days at 37.8 S shorten on March 3, so the pod comes on day 133 (May 13), after the new
    // year from a spring sowing and 33 to 13 days past a first fall freeze on day 100 to 120
    let calendars: Vec<CropCalendar> = PERCENTILES
        .iter()
        .map(|&percentile| crop_calendar(bean, &southern, &light, percentile))
        .collect();
    let feasibilities: Vec<CalendarFeasibility> = calendars
        .iter()
        .map(|calendar| calendar.feasibility.clone())
        .collect();
    let expected: Vec<CalendarFeasibility> = [33.0, 28.0, 23.0, 18.0, 13.0]
        .map(|shortfall_days| CalendarFeasibility::SeasonTooShort {
            shortfall_days,
            reason: SeasonShortfall::DayLength,
        })
        .to_vec();
    assert_eq!(feasibilities, expected);
    assert!(calendars[1]
        .notes
        .last()
        .is_some_and(|note| note.contains("Mar 3")));
}

#[test]
fn has_windows_exactly_where_the_gate_admits_it_at_a_site_with_frost() {
    let bean = need("winged-bean");
    for site in [hot_desert_site_fixture(), site_fixture()] {
        let light = own_light(&site, 0.0);
        for percentile in PERCENTILES {
            let calendar = crop_calendar(bean, &site, &light, percentile);
            assert_eq!(
                !calendar.plantings.is_empty(),
                photoperiod_gate(bean, &site, percentile).passed,
                "{} at {}",
                site.label,
                u8::from(percentile)
            );
        }
    }
}

#[test]
fn leaves_a_frost_hardy_short_day_crop_its_window_since_the_frost_does_not_end_its_picking() {
    let bean = need("winged-bean");
    assert!(!frost_hardy(bean, 0.0));
    let hardy = Crop {
        frost_offset_days: -14.0,
        ..bean.clone()
    };
    assert!(frost_hardy(&hardy, 0.0));
    let calendar = default_calendar(&hardy);
    assert_eq!(kind(&calendar.feasibility), "fits");
    assert_eq!(calendar.harvest.start, 322.0);
    assert_eq!(kind(&calendar.harvest.basis), "day-length");
}

#[test]
fn keeps_the_days_to_maturity_of_a_crop_with_no_day_length_figures() {
    let tomato = need("tomato");
    assert!(tomato.photoperiod.is_none());
    let calendar = default_calendar(tomato);
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 212.0,
            end: 272.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 80.0,
            },
        }
    );
    assert_eq!(
        citations_for(&calendar.harvest.basis, tomato, WeatherSourceId::OpenMeteo),
        ["open-meteo"]
    );
}

// citations

#[test]
fn never_attaches_a_citation_the_basis_doesnt_support() {
    let site = site_fixture();
    let light = bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0));
    for crop in catalog() {
        let calendar = crop_calendar(crop, &site, &light, P20);
        for planting in &calendar.plantings {
            match planting.basis {
                CalendarBasis::LightWindow { .. } => assert_eq!(
                    planting.citations,
                    citations_of(&crop.light.dli_min_mol_m2_day)
                ),
                CalendarBasis::CatalogWindow => assert!(planting.citations.is_empty()),
                _ => assert_eq!(planting.citations, ["open-meteo"]),
            }
        }
    }
    // a place whose normals came from NASA POWER credits it for the frost date
    let mut nasa = site_fixture();
    nasa.normals.source = WeatherSourceId::NasaPower;
    let pea = crop_calendar(need("pea-garden"), &nasa, &light, P20);
    assert_eq!(kind(&pea.plantings[0].basis), "frost-offset");
    assert_eq!(pea.plantings[0].citations, ["nasa-power"]);
}

// determinism

#[test]
fn produces_byte_identical_calendars_across_runs() {
    let crop = need("lettuce-leaf");
    let first = serde_json::to_string(&default_calendar(crop)).expect("a calendar writes as JSON");
    let second = serde_json::to_string(&default_calendar(crop)).expect("a calendar writes as JSON");
    assert_eq!(first, second);
}

// Serialization: each union member as the TypeScript writes it

/// The value writes as `written`, and reads back both from that and from `typescript`, the same
/// object as `JSON.stringify` spells it, with whole numbers bare
fn assert_round_trip<T>(value: &T, written: &str, typescript: &str)
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    assert_eq!(
        serde_json::to_string(value).expect("the value writes as JSON"),
        written
    );
    assert_eq!(
        &serde_json::from_str::<T>(written).expect("reads its own JSON"),
        value
    );
    assert_eq!(
        &serde_json::from_str::<T>(typescript).expect("reads the TypeScript's JSON"),
        value
    );
}

#[test]
fn a_frost_offset_basis_writes_its_anchor_offset_and_percentile() {
    assert_round_trip(
        &CalendarBasis::FrostOffset {
            anchor: FrostAnchor::LastSpringFreeze,
            offset_days: -14.0,
            percentile: P20,
        },
        r#"{"kind":"frost-offset","anchor":"last-spring-freeze","offsetDays":-14.0,"percentile":20}"#,
        r#"{"kind":"frost-offset","anchor":"last-spring-freeze","offsetDays":-14,"percentile":20}"#,
    );
    assert_round_trip(
        &FrostAnchor::FirstFallFreeze,
        r#""first-fall-freeze""#,
        r#""first-fall-freeze""#,
    );
}

#[test]
fn a_soil_temperature_basis_leaves_out_each_flag_it_doesnt_set() {
    assert_round_trip(
        &CalendarBasis::SoilTemperature {
            min_soil_temp_c: 13.0,
            frost_free: None,
            rains: None,
        },
        r#"{"kind":"soil-temperature","minSoilTempC":13.0}"#,
        r#"{"kind":"soil-temperature","minSoilTempC":13}"#,
    );
    assert_round_trip(
        &CalendarBasis::SoilTemperature {
            min_soil_temp_c: 13.0,
            frost_free: Some(true),
            rains: None,
        },
        r#"{"kind":"soil-temperature","minSoilTempC":13.0,"frostFree":true}"#,
        r#"{"kind":"soil-temperature","minSoilTempC":13,"frostFree":true}"#,
    );
    assert_round_trip(
        &CalendarBasis::SoilTemperature {
            min_soil_temp_c: 5.0,
            frost_free: Some(true),
            rains: Some(true),
        },
        r#"{"kind":"soil-temperature","minSoilTempC":5.0,"frostFree":true,"rains":true}"#,
        r#"{"kind":"soil-temperature","minSoilTempC":5,"frostFree":true,"rains":true}"#,
    );
}

#[test]
fn a_catalog_window_basis_writes_its_kind_alone() {
    assert_round_trip(
        &CalendarBasis::CatalogWindow,
        r#"{"kind":"catalog-window"}"#,
        r#"{"kind":"catalog-window"}"#,
    );
}

#[test]
fn a_light_window_basis_writes_its_first_adequate_month() {
    assert_round_trip(
        &CalendarBasis::LightWindow {
            first_adequate_month: 6,
        },
        r#"{"kind":"light-window","firstAdequateMonth":6}"#,
        r#"{"kind":"light-window","firstAdequateMonth":6}"#,
    );
}

#[test]
fn a_days_to_maturity_basis_writes_its_backed_off_days() {
    assert_round_trip(
        &CalendarBasis::DaysToMaturity {
            backed_off_days: 93.0,
        },
        r#"{"kind":"days-to-maturity","backedOffDays":93.0}"#,
        r#"{"kind":"days-to-maturity","backedOffDays":93}"#,
    );
}

#[test]
fn a_day_length_basis_writes_its_six_fields_in_the_typescripts_order() {
    assert_round_trip(
        &CalendarBasis::DayLength {
            critical_hours: 12.75,
            short_from: 245.0,
            to_harvest_days: 70.5,
            maturity_days: 77.0,
            latitude_deg: 33.45,
            dated_by: DatedBy::ShortDays,
        },
        r#"{"kind":"day-length","criticalHours":12.75,"shortFrom":245.0,"toHarvestDays":70.5,"maturityDays":77.0,"latitudeDeg":33.45,"datedBy":"short-days"}"#,
        r#"{"kind":"day-length","criticalHours":12.75,"shortFrom":245,"toHarvestDays":70.5,"maturityDays":77,"latitudeDeg":33.45,"datedBy":"short-days"}"#,
    );
    assert_round_trip(&DatedBy::Maturity, r#""maturity""#, r#""maturity""#);
}

#[test]
fn a_harvest_calendar_basis_writes_null_for_a_whole_season_crop_and_leaves_out_an_unset_flag() {
    assert_round_trip(
        &CalendarBasis::HarvestCalendar {
            after_freeze_days: Some(53.0),
            source_season_days: Some(178.0),
            percentile: P50,
            frost_free: None,
        },
        r#"{"kind":"harvest-calendar","afterFreezeDays":53.0,"sourceSeasonDays":178.0,"percentile":50}"#,
        r#"{"kind":"harvest-calendar","afterFreezeDays":53,"sourceSeasonDays":178,"percentile":50}"#,
    );
    assert_round_trip(
        &CalendarBasis::HarvestCalendar {
            after_freeze_days: None,
            source_season_days: None,
            percentile: P50,
            frost_free: None,
        },
        r#"{"kind":"harvest-calendar","afterFreezeDays":null,"sourceSeasonDays":null,"percentile":50}"#,
        r#"{"kind":"harvest-calendar","afterFreezeDays":null,"sourceSeasonDays":null,"percentile":50}"#,
    );
    assert_round_trip(
        &CalendarBasis::HarvestCalendar {
            after_freeze_days: None,
            source_season_days: None,
            percentile: P20,
            frost_free: Some(true),
        },
        r#"{"kind":"harvest-calendar","afterFreezeDays":null,"sourceSeasonDays":null,"percentile":20,"frostFree":true}"#,
        r#"{"kind":"harvest-calendar","afterFreezeDays":null,"sourceSeasonDays":null,"percentile":20,"frostFree":true}"#,
    );
}

#[test]
fn a_fitting_calendar_writes_its_slack() {
    assert_round_trip(
        &CalendarFeasibility::Fits { slack_days: 55.0 },
        r#"{"kind":"fits","slackDays":55.0}"#,
        r#"{"kind":"fits","slackDays":55}"#,
    );
}

#[test]
fn an_indoor_start_writes_its_weeks_before_the_day_it_goes_out() {
    assert_round_trip(
        &CalendarFeasibility::NeedsIndoorStart { weeks_before: 5.0 },
        r#"{"kind":"needs-indoor-start","weeksBefore":5.0}"#,
        r#"{"kind":"needs-indoor-start","weeksBefore":5}"#,
    );
}

#[test]
fn a_season_too_short_writes_its_shortfall_and_its_reason() {
    assert_round_trip(
        &CalendarFeasibility::SeasonTooShort {
            shortfall_days: 42.0,
            reason: SeasonShortfall::DayLength,
        },
        r#"{"kind":"season-too-short","shortfallDays":42.0,"reason":"day-length"}"#,
        r#"{"kind":"season-too-short","shortfallDays":42,"reason":"day-length"}"#,
    );
    assert_round_trip(&SeasonShortfall::Frost, r#""frost""#, r#""frost""#);
    assert_round_trip(&SeasonShortfall::Warmth, r#""warmth""#, r#""warmth""#);
}

#[test]
fn a_light_limit_writes_its_month() {
    assert_round_trip(
        &CalendarFeasibility::LightLimited { month: 7 },
        r#"{"kind":"light-limited","month":7}"#,
        r#"{"kind":"light-limited","month":7}"#,
    );
}

#[test]
fn no_thermal_data_writes_its_kind_alone() {
    assert_round_trip(
        &CalendarFeasibility::NoThermalData,
        r#"{"kind":"no-thermal-data"}"#,
        r#"{"kind":"no-thermal-data"}"#,
    );
}

/// The watermelon of `reports season-too-short with a shortfall` on half that case's heat, so it's
/// still short of it: every key of a calendar in the order the TypeScript builds it, the barren
/// harvest, and the two notes the season adds after the provenance note, each figure printed as
/// `String` prints it. The bed calendar around it writes its bed and then its entries
#[test]
fn writes_a_whole_calendar_with_its_keys_in_the_order_the_typescript_builds_them() {
    let short = site_with(vec![json!({
        "frost": frost_every_year(
            [150, 148, 146, 144, 142],
            [220, 222, 224, 226, 228],
            [70, 74, 78, 82, 86],
        ),
        "seasonGdd": season_at_every_level(900, 300),
    })]);
    let light = bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0));
    let calendar = crop_calendar(need("watermelon"), &short, &light, P20);
    // the freeze day, the backed-off days and the shortfall, as serde and as JavaScript spell them
    let spelled = |freeze: &str, backed_off: &str, shortfall: &str| {
        format!(
            concat!(
                r#"{{"cropId":"watermelon","plantings":[],"successions":[],"#,
                r#""harvest":{{"start":{freeze},"end":{freeze},"#,
                r#""basis":{{"kind":"days-to-maturity","backedOffDays":{backed_off}}}}},"#,
                r#""feasibility":{{"kind":"season-too-short","shortfallDays":{shortfall},"#,
                r#""reason":"frost"}},"frostRiskPercentile":20,"notes":["{provenance}","#,
                r#""The heat supply here stretches maturity from the catalog's 95 days to about 169","#,
                r#""The season supplies about 300 degree-days (each day's warmth above a base temperature, added up) and this crop needs 950"]}}"#,
            ),
            freeze = freeze,
            backed_off = backed_off,
            shortfall = shortfall,
            provenance = CALENDAR_PROVENANCE_NOTE,
        )
    };
    assert_round_trip(
        &calendar,
        &spelled("222.0", "0.0", "74.0"),
        &spelled("222", "0", "74"),
    );
    let bed = bed_calendar(
        &short,
        &light,
        std::slice::from_ref(need("watermelon")),
        P20,
    );
    assert_eq!(
        bed,
        BedCalendar {
            bed_id: "bed-a".to_owned(),
            entries: vec![calendar],
        }
    );
    assert!(serde_json::to_string(&bed)
        .expect("a bed calendar writes as JSON")
        .starts_with(r#"{"bedId":"bed-a","entries":[{"cropId":"watermelon","#));
}

// Branches no case of the test file reaches, each worked by hand from `calendar.ts`

/// Sweet pepper at the default site, 20 percent level: its 18 C soil minimum arrives on day 142,
/// later than the frost candidate (day 125 + 7 = 132) and its May catalog start (day 121), so the
/// soil date sets the floor and adds its note. 1600 degree-days over 155 days hold its 750 in
/// ceil(72.66) = 73 days from transplant, under its catalog 75, so it takes 75: the ceiling is day
/// 280 - 75 = 205, the indoor start is 42 days before each, and the 60 days of picking from day 217
/// end on day 277, before the frost
#[test]
fn sets_the_floor_on_the_soil_temperature_day_with_its_note_and_counts_the_indoor_start_back() {
    let calendar = default_calendar(need("pepper-sweet"));
    let soil = CalendarBasis::SoilTemperature {
        min_soil_temp_c: 18.0,
        frost_free: None,
        rains: None,
    };
    let window = |method, earliest, latest| PlantingWindow {
        method,
        earliest,
        recommended: earliest,
        latest,
        basis: soil.clone(),
        citations: vec!["open-meteo".to_owned()],
    };
    assert_eq!(
        calendar.plantings,
        [
            window(PlantingMethod::StartIndoors, 100.0, 163.0),
            window(PlantingMethod::TransplantOut, 142.0, 205.0),
        ]
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 217.0,
            end: 277.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 75.0,
            },
        }
    );
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 63.0 }
    );
    assert_eq!(calendar.notes, [CALENDAR_PROVENANCE_NOTE, SOIL_PROXY_NOTE]);
}

/// Brussels sprouts where spring is cold and the season short: the means reach 5 C on day 141, the
/// floor, and the first fall freeze on day 260 counted back 110 days is the ceiling, day 150. The
/// autumn sowing, 14 days of picking before that, would be day 136, before the floor, so the
/// spring dates stand with the note. The 135-day season is shorter than the 145 days from seed, so
/// the crop needs an indoor start, 35 days or 5 weeks before the floor, on day 106. The crop is
/// hardy, so its picking runs to day 265, past the freeze on day 260
#[test]
fn keeps_a_fall_harvest_crops_spring_dates_with_a_note_where_the_autumn_sowing_would_come_first() {
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [130, 125, 120, 115, 110],
            [255, 260, 265, 270, 275],
            [125, 135, 145, 155, 165],
        ),
        "normals": normals_with(json!({
            "monthlyMeanTempC": [-10, -8, -4, 0, 4, 10, 15, 14, 9, 3, -3, -8],
        })),
    })]);
    let calendar = calendar_for(need("brussels-sprouts"), P20, 0.0, &site);
    let soil = CalendarBasis::SoilTemperature {
        min_soil_temp_c: 5.0,
        frost_free: None,
        rains: None,
    };
    let window = |method, earliest, latest| PlantingWindow {
        method,
        earliest,
        recommended: earliest,
        latest,
        basis: soil.clone(),
        citations: vec!["open-meteo".to_owned()],
    };
    assert_eq!(
        calendar.plantings,
        [
            window(PlantingMethod::StartIndoors, 106.0, 115.0),
            window(PlantingMethod::TransplantOut, 141.0, 150.0),
        ]
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 251.0,
            end: 265.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 110.0,
            },
        }
    );
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::NeedsIndoorStart { weeks_before: 5.0 }
    );
    assert_eq!(
        calendar.notes,
        [
            CALENDAR_PROVENANCE_NOTE,
            SOIL_PROXY_NOTE,
            FALL_HARVEST_NO_ROOM_NOTE
        ]
    );
}

/// Lettuce in a March to October window under a bed lit only in June and July: the light floor is
/// June 1, day 152, and a first fall freeze on day 190 counted back 45 days is day 145, before it.
/// The floor is the light's, so the calendar names the month the light opens, June
#[test]
fn names_the_month_the_light_opens_where_the_lit_floor_comes_after_the_ceiling() {
    let crop = Crop {
        window: GrowingWindow {
            start_month: 3,
            end_month: 10,
        },
        ..need("lettuce-leaf").clone()
    };
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [130, 125, 120, 115, 110],
            [185, 190, 195, 200, 205],
            [55, 65, 75, 85, 95],
        ),
    })]);
    let light = BedLight {
        monthly_mean_dli_mol_m2_day: [1.0, 1.0, 2.0, 3.0, 4.0, 14.0, 16.0, 4.0, 4.0, 2.0, 1.0, 1.0],
        ..bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0))
    };
    let calendar = crop_calendar(&crop, &site, &light, P20);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::LightLimited { month: 6 }
    );
    assert!(calendar.plantings.is_empty());
    assert_eq!(calendar.notes, [CALENDAR_PROVENANCE_NOTE]);
}

/// Lettuce at a site whose last spring freeze is day 200: the floor is day 200 - 14 = 186, after
/// the June 30 end of its own catalog window, day 181. That end is the catalog's and no light
/// bound, so the shortfall is the frost's, 5 days
#[test]
fn refuses_a_crop_whose_frost_floor_comes_after_its_own_catalog_window_closes() {
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [205, 200, 195, 190, 185],
            [285, 290, 295, 300, 305],
            [80, 90, 100, 110, 120],
        ),
    })]);
    let calendar = calendar_for(need("lettuce-leaf"), P20, 0.0, &site);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: 5.0,
            reason: SeasonShortfall::Frost,
        }
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 290.0,
            end: 290.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 0.0,
            },
        }
    );
}

/// Moringa at Pune: warm and lit all year, so its one run is the whole year, moved to the June 1
/// start of the rains, with a slack of 364 days. With no extension harvest calendar its harvest is
/// the catalog window's, from November 1, day 305, for 30 days
#[test]
fn dates_a_frost_free_perennial_over_the_whole_year_and_picks_it_in_its_catalog_window() {
    let calendar = at_pune(need("moringa"), 0.0);
    assert_eq!(
        calendar.plantings,
        [PlantingWindow {
            method: PlantingMethod::TransplantOut,
            earliest: 152.0,
            recommended: 152.0,
            latest: 151.0,
            basis: CalendarBasis::SoilTemperature {
                min_soil_temp_c: 12.0,
                frost_free: Some(true),
                rains: Some(true),
            },
            citations: vec!["open-meteo".to_owned()],
        }]
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 305.0,
            end: 335.0,
            basis: CalendarBasis::CatalogWindow,
        }
    );
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::Fits { slack_days: 364.0 }
    );
    assert_eq!(
        calendar.notes,
        [
            FROST_FREE_NOTE,
            "The rains here fall mostly in June to October, and the sowing dates start with them",
        ]
    );
}

/// Thyme at Melbourne at the 10 percent level: the median year has no frost, so the whole-season
/// harvest runs over the setting's own pair, day 226 to day 181, and names that setting
#[test]
fn runs_a_whole_season_harvest_over_the_settings_own_pair_where_the_median_year_has_no_frost() {
    let site = melbourne();
    let light = bed_light_fixture("bed-a", 0.0, MELBOURNE_OPEN_SKY);
    let calendar = crop_calendar(need("thyme"), &site, &light, P10);
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 226.0,
            end: 181.0,
            basis: CalendarBasis::HarvestCalendar {
                after_freeze_days: None,
                source_season_days: None,
                percentile: P10,
                frost_free: None,
            },
        }
    );
}

/// Cucumber at the season-origin Phoenix: a floor of its May catalog start, day 121, a ceiling of
/// its September catalog end, day 273, and room for an autumn sowing 107 days after the floor. The
/// crop is tender, so it gets no second sowing, and both bounds are the catalog's own
#[test]
fn offers_no_autumn_sowing_to_a_tender_crop_with_room_for_one() {
    let calendar = crop_calendar(
        need("cucumber"),
        &origin_phoenix(),
        &bed_light_fixture("bed-a", 0.0, open_sky_dli(60.0)),
        P20,
    );
    assert_eq!(
        calendar.plantings,
        [PlantingWindow {
            method: PlantingMethod::DirectSow,
            earliest: 121.0,
            recommended: 121.0,
            latest: 273.0,
            basis: CalendarBasis::CatalogWindow,
            citations: Vec::new(),
        }]
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 176.0,
            end: 221.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 55.0,
            },
        }
    );
}

/// The two rules a wet season has to meet, each alone: six months above the mean holding 600 of
/// 924 mm, 65 percent, fall short of the 70 percent share, and seven holding 700 of 750 mm are
/// more months than a season
#[test]
fn names_no_season_short_of_the_share_or_longer_than_six_months() {
    assert_eq!(
        wet_season_note(&[
            100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 54.0, 54.0, 54.0, 54.0, 54.0, 54.0,
        ]),
        None
    );
    assert_eq!(
        wet_season_note(&[
            100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 10.0, 10.0, 10.0, 10.0, 10.0,
        ]),
        None
    );
}

/// A bed lit in June and July, dark in August and lit again in September: the window is the first
/// unbroken run, June to July
#[test]
fn keeps_the_first_unbroken_run_of_lit_months() {
    let crop = Crop {
        window: GrowingWindow {
            start_month: 3,
            end_month: 10,
        },
        ..need("lettuce-leaf").clone()
    };
    let light = BedLight {
        monthly_mean_dli_mol_m2_day: [
            1.0, 1.0, 2.0, 3.0, 4.0, 14.0, 16.0, 4.0, 14.0, 2.0, 1.0, 1.0,
        ],
        ..bed_light_fixture("bed-a", 0.0, open_sky_dli(36.0))
    };
    assert_eq!(
        adequate_light_window(&crop, &site_fixture(), &light),
        Some(LightWindow {
            first_month: 6,
            last_month: 7,
        })
    );
}

/// Lettuce at the default site sows from its frost date, day 125 - 14 = 111, to the June 30 end
/// of its catalog window, day 181, 70 days on: every 14 days, the last on the ceiling itself
#[test]
fn sows_the_last_succession_on_the_ceiling_where_the_interval_lands_on_it() {
    assert_eq!(
        default_calendar(need("lettuce-leaf")).successions,
        [111.0, 125.0, 139.0, 153.0, 167.0, 181.0]
    );
}

/// A harvest calendar cites the extension source first and the climate normals after it
#[test]
fn cites_a_harvest_calendar_source_before_the_climate_normals() {
    let strawberry = need("strawberry");
    assert_eq!(
        citations_for(
            &default_calendar(strawberry).harvest.basis,
            strawberry,
            WeatherSourceId::OpenMeteo
        ),
        [
            "umn-extension-2024-strawberries",
            "noaa-ncei-2021-climate-normals-1991-2020",
            "open-meteo",
        ]
    );
}

/// Tomato at a frost-free site whose months average 31 C but for 29 C in December and January:
/// below the 30 C cutoff only from day 335 to day 30, a run of 61 days, against its 80 days to
/// maturity. The soil run is that one too, so the warmth falls 80 - 61 = 19 days short, and the
/// note names Pune's rains
#[test]
fn falls_short_by_warmth_where_the_only_run_below_the_heat_cutoff_is_too_short() {
    let site = frost_free_site_fixture(json!({
        "normals": pune_normals_with(json!({
            "monthlyMeanTempC": [29, 31, 31, 31, 31, 31, 31, 31, 31, 31, 31, 29],
        })),
    }));
    let calendar = crop_calendar(need("tomato"), &site, &own_light(&site, 0.0), P20);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::SeasonTooShort {
            shortfall_days: 19.0,
            reason: SeasonShortfall::Warmth,
        }
    );
    assert!(calendar.plantings.is_empty());
    assert_eq!(
        calendar.notes,
        [
            FROST_FREE_NOTE,
            "The rains here fall mostly in June to October. This calendar doesn't model them, so sow with the rains as local practice says",
        ]
    );
}

/// Tomato where the last spring freeze is day 114: the frost date, day 114 + 7 = 121, ties with
/// its May 1 catalog start, and a tie keeps the frost date, which the floor lists first. With 166
/// frost-free days, 1600 degree-days stretch 800 to 83 days from transplant, so the ceiling is
/// day 280 - 83 = 197
#[test]
fn keeps_the_frost_date_where_it_ties_with_the_catalog_start() {
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [119, 114, 109, 104, 99],
            [275, 280, 285, 290, 295],
            [156, 166, 176, 186, 196],
        ),
    })]);
    let calendar = calendar_for(need("tomato"), P20, 0.0, &site);
    let frost = CalendarBasis::FrostOffset {
        anchor: FrostAnchor::LastSpringFreeze,
        offset_days: 7.0,
        percentile: P20,
    };
    let window = |method, earliest, latest| PlantingWindow {
        method,
        earliest,
        recommended: earliest,
        latest,
        basis: frost.clone(),
        citations: vec!["open-meteo".to_owned()],
    };
    assert_eq!(
        calendar.plantings,
        [
            window(PlantingMethod::StartIndoors, 79.0, 155.0),
            window(PlantingMethod::TransplantOut, 121.0, 197.0),
        ]
    );
}

/// Cress in a 20-day season: 25 days to maturity from sowing, quicker than its 28 days of raising,
/// so a transplant spends the floor of 1 day in the field. That's the only way it fits, so it needs
/// an indoor start 28 days before it goes out, 4 weeks. The floor is the frost date, day 150 - 14 =
/// 136, and the ceiling day 170 - 1 = 169. The crop is hardy, with room for an autumn sowing on day
/// 169 - 14 = 155, and its successions run every 10 days from the floor to the ceiling
#[test]
fn gives_a_transplant_quicker_than_its_raising_period_a_day_in_the_field() {
    let site = site_with(vec![json!({
        "frost": frost_every_year(
            [155, 150, 145, 140, 135],
            [165, 170, 175, 180, 185],
            [10, 20, 30, 40, 50],
        ),
    })]);
    let calendar = calendar_for(need("cress"), P20, 0.0, &site);
    let frost = CalendarBasis::FrostOffset {
        anchor: FrostAnchor::LastSpringFreeze,
        offset_days: -14.0,
        percentile: P20,
    };
    let window = |method, earliest, latest, basis: &CalendarBasis| PlantingWindow {
        method,
        earliest,
        recommended: earliest,
        latest,
        basis: basis.clone(),
        citations: vec!["open-meteo".to_owned()],
    };
    assert_eq!(
        calendar.plantings,
        [
            window(PlantingMethod::StartIndoors, 108.0, 141.0, &frost),
            window(PlantingMethod::TransplantOut, 136.0, 169.0, &frost),
            window(
                PlantingMethod::TransplantOut,
                155.0,
                169.0,
                &CalendarBasis::DaysToMaturity {
                    backed_off_days: 15.0,
                },
            ),
        ]
    );
    assert_eq!(
        calendar.harvest,
        HarvestWindow {
            start: 137.0,
            end: 151.0,
            basis: CalendarBasis::DaysToMaturity {
                backed_off_days: 1.0,
            },
        }
    );
    assert_eq!(calendar.successions, [136.0, 146.0, 156.0, 166.0]);
    assert_eq!(
        calendar.feasibility,
        CalendarFeasibility::NeedsIndoorStart { weeks_before: 4.0 }
    );
}
