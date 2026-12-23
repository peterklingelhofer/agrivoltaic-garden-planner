//! The planner's types held to the JSON the TypeScript writes.
//!
//! Every crop of `data/crops.resolved.json`, and each fixture `scripts/write-agro-fixtures.mjs`
//! derives from the app's own values, has to deserialize and serialize back to the JSON it came
//! from. The two are compared after `canonical`, which reads every number as an `f64`, because
//! serde_json's `Number` tells the `1` the TypeScript writes from the `1.0` serde writes for an
//! `f64`. A mismatch names the crop or fixture and the JSON pointer of the field.
//!
//! The literals in the tagged-union tests are inputs written by hand, one per variant. The
//! fixtures never are

use agv_agro::cited::{cited_computed, cited_inferred};
use agv_agro::types::{
    Backsheet, BedLight, CanopyShape, ChillMetric, Crop, DliClass, ExceedancePercentile,
    GardenPlot, GroundCover, HardinessBasis, HardinessIndexVariable, HardinessRating,
    IrrigationMethod, Licensed, MicroclimateModifierKind, Obstruction, Occluder, PerennialHarvest,
    PhotoperiodResponse, SeasonLight, Site, SkySubdivision, SoilDrainage, SoilProfile, SoilSource,
    SupportRequirement, TimezoneBasis, TrackerConfig, WaterHarvestingScale, WeatherSourceId,
};
use agv_agro::{Cited, DataTier};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Debug;

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");
const PLOT: &str = include_str!("fixtures/plot.json");
const BED_LIGHT: &str = include_str!("fixtures/bed-light.json");
const SEASON_LIGHT: &str = include_str!("fixtures/season-light.json");

const PERCENTILES: [ExceedancePercentile; 5] = [
    ExceedancePercentile::P10,
    ExceedancePercentile::P20,
    ExceedancePercentile::P30,
    ExceedancePercentile::P40,
    ExceedancePercentile::P50,
];

/// The resolved catalog's envelope, read here because the library never reads a file
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolvedCatalog {
    format: String,
    provenance: Licensed,
    crops: Vec<Crop>,
}

fn catalog() -> ResolvedCatalog {
    serde_json::from_str(CATALOG).expect("data/crops.resolved.json reads as the resolved catalog")
}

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

/// One JSON pointer token, escaped as RFC 6901 asks
fn token(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Every place `written` differs from `source`, as a JSON pointer and the two values
fn differences(source: &Value, written: &Value, pointer: &str, found: &mut Vec<String>) {
    match (source, written) {
        (Value::Object(left), Value::Object(right)) => {
            for (key, value) in left {
                let at = format!("{pointer}/{}", token(key));
                match right.get(key) {
                    Some(other) => differences(value, other, &at, found),
                    None => found.push(format!("{at}: {value} was dropped")),
                }
            }
            for (key, value) in right.iter().filter(|(key, _)| !left.contains_key(*key)) {
                found.push(format!("{pointer}/{}: {value} was added", token(key)));
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (index, (value, other)) in left.iter().zip(right).enumerate() {
                differences(value, other, &format!("{pointer}/{index}"), found);
            }
        }
        _ if source == written => {}
        _ => found.push(format!("{pointer}: {source} was written as {written}")),
    }
}

/// Writes `value` back to JSON and lists where it differs from `source`, each line led by `name`
fn mismatches<T: Serialize>(name: &str, source: &Value, value: &T) -> Vec<String> {
    let written = serde_json::to_value(value)
        .unwrap_or_else(|error| panic!("{name} doesn't serialize: {error}"));
    let mut found = Vec::new();
    differences(&canonical(source), &canonical(&written), "", &mut found);
    found
        .into_iter()
        .map(|line| format!("{name}: {line}"))
        .collect()
}

fn assert_none(found: &[String]) {
    assert!(
        found.is_empty(),
        "round-trip faults found: {}\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Reads a fixture as a `T` and checks that it writes back unchanged
fn assert_round_trip<T: Serialize + DeserializeOwned>(name: &str, text: &str) {
    let value: T =
        serde_json::from_str(text).unwrap_or_else(|error| panic!("{name} doesn't read: {error}"));
    let source: Value = serde_json::from_str(text).expect("a fixture is JSON");
    assert_none(&mismatches(name, &source, &value));
}

/// Reads one literal per variant, checks each writes back unchanged, and checks that `unknown` is
/// refused for its tag, which names no variant
fn assert_variants<T: Serialize + DeserializeOwned>(literals: &[Value], unknown: &Value) -> Vec<T> {
    let mut found = Vec::new();
    let mut read = Vec::new();
    for literal in literals {
        match serde_json::from_value::<T>(literal.clone()) {
            Ok(value) => {
                found.extend(mismatches(&literal.to_string(), literal, &value));
                read.push(value);
            }
            Err(error) => found.push(format!("{literal}: {error}")),
        }
    }
    assert_none(&found);
    let refusal = serde_json::from_value::<T>(unknown.clone())
        .err()
        .map(|error| error.to_string());
    assert!(
        refusal
            .as_deref()
            .is_some_and(|message| message.contains("unknown variant")),
        "{unknown} wasn't refused for its tag: {refusal:?}"
    );
    read
}

/// Checks each variant writes as the TypeScript union spells it and reads back from that string
fn assert_spelled<T: Serialize + DeserializeOwned + PartialEq + Debug>(spellings: &[(T, &str)]) {
    for (variant, spelled) in spellings {
        assert_eq!(
            serde_json::to_value(variant).expect("a unit variant writes"),
            json!(spelled),
            "{variant:?}"
        );
        let read: T = serde_json::from_value(json!(spelled))
            .unwrap_or_else(|error| panic!("{spelled} doesn't read: {error}"));
        assert_eq!(&read, variant);
    }
}

#[test]
fn every_resolved_crop_reads_and_writes_back_unchanged() {
    let source: Value = serde_json::from_str(CATALOG).expect("data/crops.resolved.json is JSON");
    let crops = source["crops"]
        .as_array()
        .expect("the catalog holds a crops array");
    let catalog = catalog();
    assert_eq!(catalog.format, "agv-crops-resolved/1");
    assert_eq!(catalog.crops.len(), crops.len());

    let mut found = mismatches("provenance", &source["provenance"], &catalog.provenance);
    for parsed in crops {
        let id = parsed["id"].as_str().unwrap_or("a crop with no id");
        match serde_json::from_value::<Crop>(parsed.clone()) {
            Ok(crop) => found.extend(mismatches(id, parsed, &crop)),
            Err(error) => found.push(format!("{id}: {error}")),
        }
    }
    assert_none(&found);
}

#[test]
fn the_site_fixture_reads_and_writes_back_unchanged() {
    assert_round_trip::<Site>("site.json", SITE);
}

#[test]
fn the_example_plot_reads_and_writes_back_unchanged() {
    assert_round_trip::<GardenPlot>("plot.json", PLOT);
}

#[test]
fn the_bed_light_fixture_reads_and_writes_back_unchanged() {
    assert_round_trip::<BedLight>("bed-light.json", BED_LIGHT);
}

#[test]
fn the_season_light_fixture_reads_and_writes_back_unchanged() {
    assert_round_trip::<SeasonLight>("season-light.json", SEASON_LIGHT);
}

#[test]
fn tomato_reads_its_family_light_floor_and_light_class() {
    let catalog = catalog();
    let tomato = catalog
        .crops
        .iter()
        .find(|crop| crop.id == "tomato")
        .expect("the catalog lists tomato");
    assert_eq!(tomato.taxonomy.family, "Solanaceae");
    assert_eq!(*tomato.light.dli_min_mol_m2_day.value(), 15.0);
    assert_eq!(tomato.dli_class, DliClass::Solanaceae);
}

#[test]
fn the_fixture_site_reads_its_climate_and_its_spring_freeze_at_each_percentile() {
    let site: Site = serde_json::from_str(SITE).expect("site.json reads");
    assert_eq!(site.koppen_code, "Dfa");
    let spring = &site.frost[0].last_spring_freeze;
    let days: Vec<f64> = PERCENTILES
        .iter()
        .map(|percentile| *spring.at(*percentile))
        .collect();
    assert_eq!(days, [130.0, 125.0, 120.0, 115.0, 110.0]);
}

#[test]
fn the_example_plot_reads_four_beds_and_one_fixed_array() {
    let plot: GardenPlot = serde_json::from_str(PLOT).expect("plot.json reads");
    assert_eq!(plot.beds.len(), 4);
    assert_eq!(plot.arrays.len(), 1);
    let tracker = plot.arrays[0].tracker;
    assert!(matches!(tracker, TrackerConfig::Fixed { tilt_deg, .. } if tilt_deg == 25.0));
    assert!(!tracker.is_single_axis_tracker());
}

#[test]
fn a_hardiness_rating_reads_each_scheme_and_refuses_an_unknown_one() {
    let ratings: Vec<HardinessRating> = assert_variants(
        &[
            json!({
                "scheme": "usda-2023",
                "extremeMinTempC": -23.3,
                "zoneLabel": "5b",
                "basis": "grid",
            }),
            json!({ "scheme": "rhs", "extremeMinTempC": -15, "zoneLabel": "H5" }),
            json!({
                "scheme": "nrcan",
                "zoneLabel": "5a",
                "indexTerms": [{ "variable": "frost-free-days-above-0c", "value": 140 }],
            }),
        ],
        &json!({ "scheme": "koppen", "zoneLabel": "Dfa" }),
    );
    let temperature: Vec<bool> = ratings
        .iter()
        .map(HardinessRating::is_temperature_hardiness)
        .collect();
    assert_eq!(temperature, [true, true, false]);
}

#[test]
fn an_obstruction_reads_each_kind_and_refuses_an_unknown_one() {
    let footprint = json!({
        "exterior": [
            { "xM": 0, "yM": 0 },
            { "xM": 6, "yM": 0 },
            { "xM": 6, "yM": 8 },
            { "xM": 0, "yM": 8 },
        ],
        "holes": [],
    });
    assert_variants::<Obstruction>(
        &[
            json!({
                "id": "house-1",
                "kind": "house",
                "label": "House",
                "footprint": footprint,
                "heightM": 5.5,
            }),
            json!({
                "id": "tree-1",
                "kind": "tree",
                "label": "Oak",
                "footprint": footprint,
                "crownBaseM": 2.5,
                "heightM": 12,
                "evergreen": false,
                "transmittance": 0.2,
                "leaflessTransmittance": 0.65,
            }),
        ],
        &json!({
            "id": "shed-1",
            "kind": "shed",
            "label": "Shed",
            "footprint": footprint,
            "heightM": 2,
        }),
    );
}

#[test]
fn a_tracker_reads_each_mode_and_refuses_an_unknown_one() {
    let trackers: Vec<TrackerConfig> = assert_variants(
        &[
            json!({ "mode": "fixed", "tiltDeg": 25, "surfaceAzimuthDeg": 180 }),
            json!({
                "mode": "single-axis-horizontal-ns",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
            }),
            json!({
                "mode": "single-axis-tilted",
                "axisTiltDeg": 20,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 45,
                "backtracking": false,
            }),
            json!({ "mode": "dual-axis", "maxRotationDeg": 80, "minElevationDeg": 5 }),
            json!({
                "mode": "single-axis-crop-favoring",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
                "trackFromSolarHour": 11,
                "trackUntilSolarHour": 15,
            }),
        ],
        &json!({ "mode": "two-axis", "maxRotationDeg": 80, "minElevationDeg": 5 }),
    );
    let single_axis: Vec<bool> = trackers
        .iter()
        .map(TrackerConfig::is_single_axis_tracker)
        .collect();
    assert_eq!(single_axis, [false, true, true, false, true]);
}

#[test]
fn a_perennial_harvest_reads_each_kind_and_refuses_an_unknown_one() {
    assert_variants::<PerennialHarvest>(
        &[
            json!({
                "kind": "after-last-freeze",
                "afterFreezeDays": 185,
                "sourceSeasonDays": 178,
                "citations": [
                    "umn-extension-2024-horseradish",
                    "noaa-ncei-2021-climate-normals-1991-2020",
                ],
            }),
            json!({ "kind": "whole-season", "citations": ["illinois-extension-herbs-chives"] }),
        ],
        &json!({ "kind": "before-first-freeze", "citations": ["illinois-extension-herbs-chives"] }),
    );
}

#[test]
fn a_cited_record_reads_each_provenance_and_refuses_an_unknown_one() {
    let records: Vec<Cited<f64>> = assert_variants(
        &[
            json!({
                "provenance": "verbatim",
                "value": 0.2,
                "tier": "B",
                "citations": ["zhang2025-tipping-points"],
                "caveat": null,
            }),
            json!({
                "provenance": "derived",
                "value": 0.35,
                "tier": "A",
                "citations": ["laub2022-shade-meta"],
                "derivation": "Read off the fitted curve at the 80 percent yield level",
                "caveat": null,
            }),
            json!({
                "provenance": "inferred",
                "value": -40,
                "tier": "C",
                "citations": ["fao-ecocrop"],
                "basis": "A curated cold-hardiness floor on ECOCROP's killing temperature",
                "caveat": null,
            }),
            json!({
                "provenance": "computed",
                "value": 12.5,
                "tier": "B",
                "citations": ["fao56-allen1998"],
                "model": "FAO-56 Penman-Monteith",
                "caveat": "Over a typical year",
            }),
            json!({
                "provenance": "unsourced",
                "value": 17,
                "tier": null,
                "citations": [],
                "justification": "A greenhouse controls airflow, and a field bed can't",
                "caveat": null,
            }),
        ],
        &json!({
            "provenance": "quoted",
            "value": 1,
            "tier": "A",
            "citations": [],
            "caveat": null,
        }),
    );
    let values: Vec<f64> = records.iter().map(|record| *record.value()).collect();
    assert_eq!(values, [0.2, 0.35, -40.0, 12.5, 17.0]);
}

#[test]
fn the_two_new_constructors_write_what_the_typescript_ones_write() {
    let inferred = cited_inferred(
        15.0,
        &["runkle2011-vegetable-dli"],
        "Vine crops as a group",
        None,
    );
    assert_none(&mismatches(
        "cited_inferred",
        &json!({
            "provenance": "inferred",
            "value": 15,
            "tier": "C",
            "citations": ["runkle2011-vegetable-dli"],
            "basis": "Vine crops as a group",
            "caveat": null,
        }),
        &inferred,
    ));
    let computed = cited_computed(
        0.4,
        DataTier::B,
        &["laub2022-shade-meta"],
        "Laub crop-group curve",
        Some("Season-cumulative"),
    );
    assert_none(&mismatches(
        "cited_computed",
        &json!({
            "provenance": "computed",
            "value": 0.4,
            "tier": "B",
            "citations": ["laub2022-shade-meta"],
            "model": "Laub crop-group curve",
            "caveat": "Season-cumulative",
        }),
        &computed,
    ));
}

#[test]
fn an_exceedance_percentile_is_the_bare_number() {
    for (percentile, number) in PERCENTILES.into_iter().zip([10, 20, 30, 40, 50]) {
        assert_eq!(
            serde_json::to_value(percentile).expect("a percentile writes"),
            json!(number)
        );
        let read: ExceedancePercentile =
            serde_json::from_value(json!(number)).expect("a listed percentile reads");
        assert_eq!(read, percentile);
    }
    assert!(serde_json::from_value::<ExceedancePercentile>(json!(25)).is_err());
    assert!(serde_json::from_value::<ExceedancePercentile>(json!("20")).is_err());
}

#[test]
fn an_optional_field_is_written_only_while_it_holds_a_value() {
    let bare = json!({
        "phUnits": 6.5,
        "textureClass": "loam",
        "drainage": "well",
        "effectiveDepthM": 1.5,
        "organicMatterFraction": 0.04,
        "sourceId": "default",
    });
    let sampled = json!({
        "phUnits": 5.9,
        "textureClass": "silt-loam",
        "drainage": "moderate",
        "effectiveDepthM": 1.2,
        "organicMatterFraction": 0.031,
        "sourceId": "soilgrids",
        "sampledKm": 3.2,
        "unreachable": true,
    });
    let quad = json!({
        "corners": {
            "vertices": [
                { "xM": 0, "yM": 0, "zM": 2.6 },
                { "xM": 1.1, "yM": 0, "zM": 2.6 },
                { "xM": 1.1, "yM": 1.7, "zM": 3.4 },
                { "xM": 0, "yM": 1.7, "zM": 3.4 },
            ],
        },
    });
    let mut leafy = quad.clone();
    leafy["transmittance"] = json!(0.2);
    leafy["leaflessTransmittance"] = json!(0.65);

    let mut found = Vec::new();
    for literal in [&bare, &sampled] {
        let soil: SoilProfile = serde_json::from_value(literal.clone()).expect("a soil reads");
        found.extend(mismatches("soil", literal, &soil));
    }
    for literal in [&quad, &leafy] {
        let occluder: Occluder =
            serde_json::from_value(literal.clone()).expect("an occluder reads");
        found.extend(mismatches("occluder", literal, &occluder));
    }
    assert_none(&found);

    let soil: SoilProfile = serde_json::from_value(sampled).expect("a soil reads");
    assert_eq!(soil.sampled_km, Some(3.2));
    assert!(soil.is_map_soil());
}

/// The variants that no crop and no fixture holds, each spelled as its TypeScript union spells it.
/// The catalog and the fixtures cover the rest, and `water_spec.rs` covers the soil textures
#[test]
fn every_variant_the_data_leaves_out_is_spelled_as_the_typescript_spells_it() {
    assert_spelled(&[
        (CanopyShape::Sphere, "sphere"),
        (CanopyShape::Hemisphere, "hemisphere"),
        (CanopyShape::Ellipsoid, "ellipsoid"),
        (CanopyShape::Cone, "cone"),
        (CanopyShape::Cylinder, "cylinder"),
        (CanopyShape::Columnar, "columnar"),
        (CanopyShape::Vase, "vase"),
        (CanopyShape::Spreading, "spreading"),
        (CanopyShape::FlatDisc, "flat-disc"),
        (CanopyShape::Irregular, "irregular"),
    ]);
    assert_spelled(&[
        (SupportRequirement::None, "none"),
        (SupportRequirement::Stake, "stake"),
        (SupportRequirement::Cage, "cage"),
        (SupportRequirement::Trellis, "trellis"),
        (SupportRequirement::Arbor, "arbor"),
        (SupportRequirement::Espalier, "espalier"),
    ]);
    assert_spelled(&[
        (PhotoperiodResponse::Flowering, "flowering"),
        (PhotoperiodResponse::StorageOrgan, "storage-organ"),
    ]);
    assert_spelled(&[
        (ChillMetric::ChillingHours, "chilling-hours"),
        (ChillMetric::UtahChillUnits, "utah-chill-units"),
        (ChillMetric::DynamicChillPortions, "dynamic-chill-portions"),
    ]);
    assert_spelled(&[
        (HardinessBasis::Grid, "grid"),
        (HardinessBasis::WeatherRecord, "weather-record"),
    ]);
    assert_spelled(&[
        (
            HardinessIndexVariable::ColdestMonthMeanDailyMinTemp,
            "coldest-month-mean-daily-min-temp",
        ),
        (
            HardinessIndexVariable::FrostFreeDaysAbove0c,
            "frost-free-days-above-0c",
        ),
        (
            HardinessIndexVariable::JuneToNovemberRainfall,
            "june-to-november-rainfall",
        ),
        (
            HardinessIndexVariable::WarmestMonthMeanDailyMaxTemp,
            "warmest-month-mean-daily-max-temp",
        ),
        (
            HardinessIndexVariable::JanuaryRainfallWinterHarshness,
            "january-rainfall-winter-harshness",
        ),
        (HardinessIndexVariable::MaxSnowDepth, "max-snow-depth"),
        (HardinessIndexVariable::MaxWindGust, "max-wind-gust"),
    ]);
    assert_spelled(&[
        (SoilDrainage::VeryPoor, "very-poor"),
        (SoilDrainage::Poor, "poor"),
        (SoilDrainage::Moderate, "moderate"),
        (SoilDrainage::Well, "well"),
        (SoilDrainage::Excessive, "excessive"),
    ]);
    assert_spelled(&[
        (SoilSource::Soilgrids, "soilgrids"),
        (SoilSource::Ssurgo, "ssurgo"),
        (SoilSource::User, "user"),
        (SoilSource::Default, "default"),
    ]);
    assert_spelled(&[
        (TimezoneBasis::Upstream, "upstream"),
        (TimezoneBasis::NearestZone, "nearest-zone"),
    ]);
    assert_spelled(&[
        (WeatherSourceId::OpenMeteo, "open-meteo"),
        (WeatherSourceId::PvgisSarah3, "pvgis-sarah3"),
        (WeatherSourceId::NsrdbPsm3, "nsrdb-psm3"),
        (WeatherSourceId::NasaPower, "nasa-power"),
        (WeatherSourceId::UserUpload, "user-upload"),
    ]);
    assert_spelled(&[
        (SkySubdivision::TregenzaMf1, "tregenza-mf1"),
        (SkySubdivision::ReinhartMf2, "reinhart-mf2"),
        (SkySubdivision::ReinhartMf4, "reinhart-mf4"),
    ]);
    assert_spelled(&[
        (IrrigationMethod::None, "none"),
        (IrrigationMethod::Hand, "hand"),
        (IrrigationMethod::Sprinkler, "sprinkler"),
        (IrrigationMethod::Drip, "drip"),
        (IrrigationMethod::SubsurfaceDrip, "subsurface-drip"),
        (IrrigationMethod::Flood, "flood"),
    ]);
    assert_spelled(&[
        (MicroclimateModifierKind::ThermalMass, "thermal-mass"),
        (MicroclimateModifierKind::Windbreak, "windbreak"),
        (MicroclimateModifierKind::WaterBody, "water-body"),
        (MicroclimateModifierKind::StoneWall, "stone-wall"),
        (MicroclimateModifierKind::Hedge, "hedge"),
    ]);
    assert_spelled(&[
        (WaterHarvestingScale::MicroBasin, "micro-basin"),
        (WaterHarvestingScale::MacroCatchment, "macro-catchment"),
    ]);
    assert_spelled(&[
        (GroundCover::BareSoil, "bare-soil"),
        (GroundCover::Grass, "grass"),
        (GroundCover::WoodChip, "wood-chip"),
        (GroundCover::StrawMulch, "straw-mulch"),
        (GroundCover::LightGravel, "light-gravel"),
    ]);
    assert_spelled(&[
        (Backsheet::GlassGlass, "glass-glass"),
        (Backsheet::White, "white"),
        (Backsheet::Black, "black"),
    ]);
}
