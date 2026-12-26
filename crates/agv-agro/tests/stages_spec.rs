//! The companion rules, the space stage and the interactions stage held to the TypeScript they
//! were ported from.
//!
//! The rules come from `data/companions.resolved.json` and the crops from
//! `data/crops.resolved.json`, both read with `include_str!` because the library never reads a
//! file. A rule round-trips to the JSON it came from after `canonical`, as in `types_spec.rs`.
//! Every case of `src/recommend/stages/space.test.ts` is here one to one, the one that runs the
//! whole pipeline held to the stage's half of it. The interactions stage has no TypeScript test of
//! its own, so its cases are the stage's arithmetic worked by hand on the shipped rules, and every
//! expected sentence is the TypeScript's template filled in by hand

use std::collections::BTreeMap;
use std::sync::OnceLock;

use agv_agro::stages::{
    assign_canopy_tier, crowding_index, crowding_yield_penalty, grade_weight, interactions_stage,
    max_crowding_yield_penalty, rotation_violation, rule_applies_in_context, rule_effect,
    space_stage, InteractionContext, RuleEffect, MAX_INTERACTION_BONUS, ROOT_DEPTH_FLOOR_M,
};
use agv_agro::types::{
    partition_companion_rules, rule_endpoint_matches, Bed, CanopyTier, CompanionRule, Crop,
    GardenPlot, LimitingFactor, LimitingFactorKind, PartitionedCompanionRules, PipelineStage,
    PlantingScale, PvArray, RefType, ResolvedCompanions, ScorableCompanionRule, ScorableGrade,
    TrackerConfig, Valence,
};
use agv_sim::geometry::{self as sim, derived_array_metrics};
use serde::Deserialize;
use serde_json::{json, Value};

const COMPANIONS: &str = include_str!("../../../data/companions.resolved.json");
const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const PLOT: &str = include_str!("fixtures/plot.json");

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

fn crop(id: &str) -> &'static Crop {
    catalog()
        .iter()
        .find(|crop| crop.id == id)
        .unwrap_or_else(|| panic!("missing fixture crop {id}"))
}

fn companions() -> &'static ResolvedCompanions {
    static DOCUMENT: OnceLock<ResolvedCompanions> = OnceLock::new();
    DOCUMENT.get_or_init(|| {
        serde_json::from_str(COMPANIONS)
            .expect("data/companions.resolved.json reads as the resolved companions")
    })
}

fn partitioned() -> &'static PartitionedCompanionRules {
    static PARTITIONED: OnceLock<PartitionedCompanionRules> = OnceLock::new();
    PARTITIONED.get_or_init(|| partition_companion_rules(&companions().rules))
}

fn scorable(id: &str) -> &'static ScorableCompanionRule {
    partitioned()
        .scorable
        .iter()
        .find(|rule| rule.id == id)
        .unwrap_or_else(|| panic!("missing scorable rule {id}"))
}

fn plot() -> GardenPlot {
    serde_json::from_str(PLOT).expect("plot.json reads")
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

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "{actual} isn't {expected}"
    );
}

/// `bedFixture('bed-a')` from `src/recommend/testkit.ts`: 4 by 3 m of loam on drip, with 1.5 m
/// of soil and raised 0.3 m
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

/// `bedOfDepth` from `space.test.ts`: the testkit's bed on the ground, over this much soil
fn bed_of_depth(effective_depth_m: f64) -> Bed {
    let mut bed = bed_fixture();
    bed.raised_height_m = 0.0;
    bed.soil.effective_depth_m = effective_depth_m;
    bed
}

/// The TypeScript tests' `familyOf: () => null`
fn no_family(_: &str) -> Option<String> {
    None
}

/// `familyLookup(catalog)` from `src/recommend/pipeline.ts`
fn catalog_family(id: &str) -> Option<String> {
    catalog()
        .iter()
        .find(|crop| crop.id == id)
        .map(|crop| crop.taxonomy.family.clone())
}

fn history(seasons: &[(u32, &[&str])]) -> BTreeMap<u32, Vec<String>> {
    seasons
        .iter()
        .map(|(season, ids)| (*season, ids.iter().map(|id| (*id).to_owned()).collect()))
        .collect()
}

/// A bed context in the fixture site's climate, `Dfa`, with the shipped functional groups
fn context<'a>(
    candidate: &'a Crop,
    selected: &'a [&'a Crop],
    history_by_year: &'a BTreeMap<u32, Vec<String>>,
    family_of: &'a dyn Fn(&str) -> Option<String>,
) -> InteractionContext<'a> {
    InteractionContext {
        candidate,
        selected,
        history_by_year,
        family_of,
        koppen_code: "Dfa",
        scale: PlantingScale::Bed,
        functional_groups: &companions().functional_groups,
    }
}

// The companion rules

#[test]
fn every_rule_and_rotation_constraint_reads_and_writes_back_unchanged() {
    let source: Value = serde_json::from_str(COMPANIONS).expect("the companions file is JSON");
    let document = companions();
    assert_eq!(document.format, "agv-companions-resolved/1");
    assert_eq!(document.generated_from, "src/data/companions.ts");

    let rules = source["rules"]
        .as_array()
        .expect("the file holds a rules array");
    assert_eq!(document.rules.len(), rules.len());
    for (parsed, rule) in rules.iter().zip(&document.rules) {
        let id = parsed["id"].as_str().unwrap_or("a rule with no id");
        // the grade the file states picks the shape that read it
        let shape = match rule {
            CompanionRule::Scorable(_) => "A or B",
            CompanionRule::Experimental(_) => "C",
            CompanionRule::Folklore(_) => "D or E",
        };
        let grade = parsed["grade"].as_str().unwrap_or("none");
        assert!(shape.contains(grade), "{id}: grade {grade} read as {shape}");
        let written = serde_json::to_value(rule).expect("a rule writes");
        assert_eq!(canonical(parsed), canonical(&written), "{id}");
    }

    let rotation = source["rotation"]
        .as_array()
        .expect("the file holds a rotation array");
    let ids: Vec<&str> = document
        .rotation
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "rotation-brassica-clubroot",
            "rotation-solanaceae-wilt",
            "rotation-allium-white-rot",
        ]
    );
    for (parsed, constraint) in rotation.iter().zip(&document.rotation) {
        let written = serde_json::to_value(constraint).expect("a constraint writes");
        assert_eq!(canonical(parsed), canonical(&written), "{}", constraint.id);
    }

    let written = serde_json::to_value(document).expect("the document writes");
    assert_eq!(canonical(&source), canonical(&written));

    let partition = partitioned();
    assert_eq!(
        (
            partition.scorable.len(),
            partition.experimental.len(),
            partition.folklore.len(),
        ),
        (12, 6, 13)
    );
}

/// The union is untagged, so a rule reads as the first shape that takes it. A grade outside its
/// shape, a key the shape doesn't name and a missing key each leave no shape that does
#[test]
fn a_rule_whose_keys_dont_fit_its_grade_is_refused() {
    let source: Value = serde_json::from_str(COMPANIONS).expect("the companions file is JSON");
    let rule = |id: &str| -> Value {
        source["rules"]
            .as_array()
            .and_then(|rules| rules.iter().find(|rule| rule["id"] == id))
            .cloned()
            .unwrap_or_else(|| panic!("missing rule {id}"))
    };
    let mut scorable_as_c = rule("ler-cereal-legume");
    scorable_as_c["grade"] = json!("C");
    let mut experimental_with_effect = rule("juglone-inhibition");
    experimental_with_effect["studyCount"] = json!(3);
    let mut experimental_shown_as_folklore = rule("juglone-inhibition");
    experimental_shown_as_folklore["display"] = json!("folklore-panel");
    let mut folklore_without_contradictions = rule("aromatic-herbs-repel-pests");
    folklore_without_contradictions
        .as_object_mut()
        .expect("a rule is an object")
        .remove("contradictedBy");
    for refused in [
        scorable_as_c,
        experimental_with_effect,
        experimental_shown_as_folklore,
        folklore_without_contradictions,
    ] {
        assert!(
            serde_json::from_value::<CompanionRule>(refused.clone()).is_err(),
            "{refused} was read"
        );
    }
}

#[test]
fn an_endpoint_matches_by_id_by_family_and_through_each_functional_group() {
    let groups = &companions().functional_groups;
    let matches = |reference: &str, ref_type: RefType, crop_id: &str, family: &str| {
        rule_endpoint_matches(reference, ref_type, crop_id, family, groups)
    };
    // a taxon is a crop id, whatever the family, and never a family that shares its spelling
    assert!(matches("tomato", RefType::Taxon, "tomato", "Solanaceae"));
    assert!(!matches("tomato", RefType::Taxon, "potato", "Solanaceae"));
    assert!(!matches(
        "Solanaceae",
        RefType::Taxon,
        "tomato",
        "Solanaceae"
    ));
    // a family is the family, whatever the id
    assert!(matches(
        "Solanaceae",
        RefType::Family,
        "potato",
        "Solanaceae"
    ));
    assert!(!matches(
        "Solanaceae",
        RefType::Family,
        "kale",
        "Brassicaceae"
    ));

    // the table `FUNCTIONAL_GROUPS` in `src/data/companions.ts` writes
    let table: [(&str, &[&str]); 9] = [
        ("legume", &["Fabaceae"]),
        ("cereal", &["Poaceae"]),
        (
            "heavy-feeder",
            &["Solanaceae", "Cucurbitaceae", "Brassicaceae", "Poaceae"],
        ),
        ("aromatic-herb", &["Lamiaceae", "Apiaceae"]),
        (
            "insectary",
            &["Asteraceae", "Apiaceae", "Boraginaceae", "Lamiaceae"],
        ),
        ("non-host-green-cover", &["Fabaceae", "Poaceae"]),
        ("trap-crop", &["Cucurbitaceae", "Brassicaceae"]),
        ("nurse", &["Fabaceae", "Poaceae", "Asteraceae"]),
        ("any-crop", &[]),
    ];
    assert_eq!(groups.len(), table.len());
    for (group, families) in table {
        assert_eq!(groups[group], families, "{group}");
        for &family in families {
            assert!(
                matches(group, RefType::Group, "a-crop", family),
                "{family} stands in for {group}"
            );
        }
        // Rosaceae is in no group, so only `any-crop` takes it
        assert_eq!(
            matches(group, RefType::Group, "apple", "Rosaceae"),
            group == "any-crop",
            "{group} and Rosaceae"
        );
    }
    // a group the table doesn't name takes nothing
    assert!(!matches(
        "woody-perennial",
        RefType::Group,
        "pawpaw",
        "Annonaceae"
    ));
}

// The space stage, from `space.test.ts`: root depth is a limit, and no crop is excluded on it

#[test]
fn passes_a_crop_whose_roots_would_go_deeper_than_the_bed_with_the_reason_and_the_cost() {
    let tomato = crop("tomato");
    let depth = tomato.roots.max_effective_depth_m;
    assert!(depth > 0.3);
    let outcome = space_stage(tomato, &bed_of_depth(0.3), &[], 5.0);
    assert!(outcome.passed);
    let limiting = outcome.limiting.expect("the roots limit the crop");
    assert_eq!(limiting.cause, LimitingFactorKind::RootDepth);
    assert!((limiting.membership - 0.3 / depth).abs() < 5e-7);
    // `{:.2}` prints a depth as `toFixed(2)` does wherever the depth isn't an exact tie
    assert_eq!(
        limiting.explanation,
        format!(
            "Roots would reach {depth:.2} m in deep soil and this bed offers 0.30 m, so it will need watering more often"
        )
    );
}

#[test]
fn still_excludes_below_the_floor_which_is_a_tray_and_not_a_bed() {
    let outcome = space_stage(
        crop("tomato"),
        &bed_of_depth(ROOT_DEPTH_FLOOR_M - 0.05),
        &[],
        5.0,
    );
    assert!(!outcome.passed);
    let limiting = outcome.limiting.expect("the floor refuses the crop");
    assert_eq!(limiting.cause, LimitingFactorKind::RootDepth);
    assert!(
        limiting
            .explanation
            .contains("less than the 0.20 m minimum for a bed"),
        "{}",
        limiting.explanation
    );
}

#[test]
fn says_nothing_about_roots_in_a_bed_that_holds_them() {
    let tomato = crop("tomato");
    let outcome = space_stage(
        tomato,
        &bed_of_depth(tomato.roots.max_effective_depth_m + 0.1),
        &[],
        5.0,
    );
    assert!(outcome.passed);
    assert_eq!(outcome.limiting, None);
}

/// Not in `space.test.ts`: a raised bed adds its height to the soil below it. Tomato's 1.1 m of
/// roots fit 0.9 m of soil raised 0.3 m, and the same soil on the ground limits it
#[test]
fn a_raised_bed_adds_its_height_to_the_soil_the_roots_reach() {
    let tomato = crop("tomato");
    assert_eq!(tomato.roots.max_effective_depth_m, 1.1);
    let mut raised = bed_of_depth(0.9);
    raised.raised_height_m = 0.3;
    assert_eq!(space_stage(tomato, &raised, &[], 5.0).limiting, None);
    let limiting = space_stage(tomato, &bed_of_depth(0.9), &[], 5.0)
        .limiting
        .expect("0.9 m of soil limits the roots");
    assert_eq!(limiting.cause, LimitingFactorKind::RootDepth);
}

/// The TypeScript runs the whole pipeline over this bed and reads a marginal verdict carrying the
/// root-depth factor. The pipeline isn't ported, so this holds the stage to its half: a pass that
/// carries the factor, written as the JSON `pipeline.ts` reads, which it puts on the marginal
/// verdict when no light, climate or soil factor comes first
#[test]
fn reaches_the_ranking_as_a_marginal_verdict_carrying_the_root_depth_factor() {
    let outcome = space_stage(crop("tomato"), &bed_of_depth(0.3), &[], 5.0);
    let written = serde_json::to_value(&outcome).expect("an outcome writes");
    assert_eq!(written["passed"], json!(true));
    assert_eq!(written["limiting"]["stage"], json!("space-structure"));
    assert_eq!(
        written["limiting"]["cause"],
        json!({ "kind": "root-depth" })
    );
}

#[test]
fn refuses_a_crop_wider_than_its_bed_and_says_how_wide() {
    let pumpkin = crop("pumpkin");
    assert_eq!(pumpkin.footprint.width_m.typical_m, 3.5);
    assert_eq!(pumpkin.footprint.years_to_mature, None);
    let mut bed = bed_fixture();
    bed.area_m2 = 9.0;
    let outcome = space_stage(pumpkin, &bed, &[], 5.0);
    assert!(!outcome.passed);
    let footprint = std::f64::consts::PI * 1.75 * 1.75;
    assert_eq!(
        outcome.limiting,
        Some(LimitingFactor {
            stage: PipelineStage::SpaceStructure,
            cause: LimitingFactorKind::Footprint,
            membership: 9.0 / footprint,
            explanation: "At year 5 this crop spreads to about 3.5 m across, more than the 9.0 square meter bed can hold".to_owned(),
        })
    );
}

/// Two plants at catalog spacing overlap where the canopy is wider than the spacing, and one
/// plant's square of the bed adds its share. Pumpkin's 3.5 m canopy on 1.8 m spacing passes the
/// cap of 2, where the penalty is the whole unsourced 45 percent
#[test]
fn crowding_counts_the_canopy_overlap_and_the_bed_share() {
    let bed = bed_fixture();
    // tomato's canopy is its spacing, so only its 0.36 square meters of a 12 square meter bed count
    assert_close(crowding_index(crop("tomato"), &bed), 0.36 / 12.0);
    assert_eq!(crowding_index(crop("pumpkin"), &bed), 2.0);
    assert_eq!(crowding_yield_penalty(0.0), 0.0);
    assert_close(crowding_yield_penalty(2.0), 0.45);
    assert_close(crowding_yield_penalty(1.0), 0.5f64.powf(0.8) * 0.45);

    let claim = serde_json::to_value(max_crowding_yield_penalty()).expect("a claim writes");
    assert_eq!(
        claim,
        json!({
            "provenance": "unsourced",
            "value": 0.45,
            "tier": null,
            "citations": [],
            "justification": "The most that crowding may cost a crop, 45 percent at a crowding index of 2, is this app’s own figure. No cited source measures a garden bed’s yield against its planting density. The crowding index is this app’s own as well: the overlap of catalog spacings plus the bed’s own area limit",
            "caveat": null,
        })
    );
}

/// The saved plot's metrics came from the same physics through the browser, so converting its
/// arrays and asking `agv-sim` again is a round trip through two paths
#[test]
fn the_example_arrays_convert_to_the_physics_and_give_back_their_saved_metrics() {
    let plot = plot();
    assert!(!plot.arrays.is_empty());
    let mut worst = 0.0f64;
    for array in &plot.arrays {
        let metrics = derived_array_metrics(&sim::PvArray::from(array));
        let saved = array.derived;
        for (name, computed, recorded) in [
            (
                "groundCoverRatio",
                metrics.ground_cover_ratio,
                saved.ground_cover_ratio,
            ),
            (
                "projectedGroundCoverRatio",
                metrics.projected_ground_cover_ratio,
                saved.projected_ground_cover_ratio,
            ),
            ("maxHeightM", metrics.max_height_m, saved.max_height_m),
            (
                "nameplateDcKw",
                metrics.nameplate_dc_kw,
                saved.nameplate_dc_kw,
            ),
            (
                "nameplateAcKw",
                metrics.nameplate_ac_kw,
                saved.nameplate_ac_kw,
            ),
        ] {
            let difference = (computed - recorded).abs();
            assert!(
                difference <= 1e-9,
                "{}: {name} computes {computed} against the saved {recorded}",
                array.id
            );
            worst = worst.max(difference);
        }
    }
    assert!(worst <= 1e-9);
}

/// `flattenArray` in `src/sim/rust-core.ts` packs an array and `agv-web` unpacks it. The
/// conversion maps the same fields, the two single-axis modes onto one variant. A tracker that
/// stores no height for its module plane above the axis takes the default for its module stack,
/// which is 0.2 m on these two modules high, and one that stores a height keeps it, 0 included
#[test]
fn every_tracker_mode_converts_as_the_browser_packs_it() {
    let base = plot().arrays.remove(0);
    let converted = sim::PvArray::from(&base);
    assert_eq!(
        converted,
        sim::PvArray {
            geometry: sim::RowGeometry {
                collector_width_m: 3.524,
                pitch_m: 9.0,
                // fourteen panels of 1.134 m, as the page lays a row
                row_length_m: 14.0 * 1.134,
                row_count: 3,
                modules_per_row: 14,
                clearance_height_m: 2.6,
                row_azimuth_deg: 90.0,
                origin_m: agv_sim::geom::Vec2M { x_m: 0.0, y_m: 0.0 },
            },
            tracker: sim::Tracker::Fixed {
                tilt_deg: 25.0,
                surface_azimuth_deg: 180.0,
            },
            module: sim::ModuleSpec {
                width_m: 1.134,
                height_m: 1.762,
                nameplate_wp: 430.0,
                bifaciality_factor: 0.7,
                transmittance_fraction: 0.0,
                rear_reflectance: 0.05,
            },
        }
    );
    let modes = [
        (
            json!({
                "mode": "single-axis-horizontal-ns",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
            }),
            sim::Tracker::SingleAxis {
                horizontal_ns: true,
                axis_tilt_deg: 0.0,
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: true,
                panels_above_axis_m: 0.2,
            },
        ),
        (
            json!({
                "mode": "single-axis-horizontal-ns",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
                "panelsAboveAxisM": 0.35,
            }),
            sim::Tracker::SingleAxis {
                horizontal_ns: true,
                axis_tilt_deg: 0.0,
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: true,
                panels_above_axis_m: 0.35,
            },
        ),
        (
            json!({
                "mode": "single-axis-tilted",
                "axisTiltDeg": 20,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 45,
                "backtracking": false,
            }),
            sim::Tracker::SingleAxis {
                horizontal_ns: false,
                axis_tilt_deg: 20.0,
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 45.0,
                backtracking: false,
                panels_above_axis_m: 0.2,
            },
        ),
        (
            json!({ "mode": "dual-axis", "maxRotationDeg": 80, "minElevationDeg": 5 }),
            sim::Tracker::DualAxis {
                max_rotation_deg: 80.0,
                min_elevation_deg: 5.0,
            },
        ),
        // the JSON the page sends for the default schedule
        (
            json!({
                "mode": "single-axis-crop-favoring",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
                "trackFromSolarHour": 11,
                "trackUntilSolarHour": 15,
            }),
            sim::Tracker::CropFavoring {
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: true,
                track_from_solar_hour: 11.0,
                track_until_solar_hour: 15.0,
                panels_above_axis_m: 0.2,
            },
        ),
        // a stored 0 is a height, and the default doesn't replace it
        (
            json!({
                "mode": "single-axis-crop-favoring",
                "axisTiltDeg": 0,
                "axisAzimuthDeg": 180,
                "maxRotationDeg": 60,
                "backtracking": true,
                "trackFromSolarHour": 11,
                "trackUntilSolarHour": 15,
                "panelsAboveAxisM": 0,
            }),
            sim::Tracker::CropFavoring {
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: true,
                track_from_solar_hour: 11.0,
                track_until_solar_hour: 15.0,
                panels_above_axis_m: 0.0,
            },
        ),
    ];
    for (tracker, expected) in modes {
        let mut array = base.clone();
        array.tracker = serde_json::from_value(tracker).expect("a tracker reads");
        let converted = sim::PvArray::from(&array);
        assert_eq!(converted.tracker, expected);
        assert_eq!(converted.geometry, sim::PvArray::from(&base).geometry);
    }
}

/// The default height of the module plane above a tracker's axis follows the module stack: 0.1 m
/// for one module up the slope and 0.2 m for two or more, a fixed row and a dual-axis column have
/// none, and an array that stores nothing serializes without the field
#[test]
fn a_tracker_that_stores_no_plane_height_takes_the_default_for_its_module_stack() {
    let tracker = || {
        serde_json::from_value(json!({
            "mode": "single-axis-horizontal-ns",
            "axisTiltDeg": 0,
            "axisAzimuthDeg": 180,
            "maxRotationDeg": 60,
            "backtracking": true,
        }))
        .expect("a tracker reads")
    };
    let mut array = plot().arrays.remove(0);
    array.tracker = tracker();
    let plane = |array: &PvArray| match sim::PvArray::from(array).tracker {
        sim::Tracker::SingleAxis {
            panels_above_axis_m,
            ..
        } => panels_above_axis_m,
        other => panic!("not a single-axis tracker: {other:?}"),
    };
    // a 3.524 m collector of 1.762 m modules is two high, and of 3.524 m modules one high
    assert_eq!(plane(&array), 0.2);
    array.module.height_m = 3.524;
    assert_eq!(plane(&array), 0.1);
    array.module.height_m = 1.0;
    assert_eq!(plane(&array), 0.2);
    // the field is optional on the way in and absent on the way out
    let sent = serde_json::to_value(array.tracker).expect("a tracker writes");
    assert!(sent.get("panelsAboveAxisM").is_none(), "{sent}");
    array.tracker = serde_json::from_value(json!({
        "mode": "single-axis-horizontal-ns",
        "axisTiltDeg": 0,
        "axisAzimuthDeg": 180,
        "maxRotationDeg": 60,
        "backtracking": true,
        "panelsAboveAxisM": 0.15,
    }))
    .expect("a tracker reads");
    let sent = serde_json::to_value(array.tracker).expect("a tracker writes");
    assert_eq!(sent.get("panelsAboveAxisM"), Some(&json!(0.15)), "{sent}");
    assert_eq!(plane(&array), 0.15);
    // a fixed row and a dual-axis column have no axis for the plane to stand off
    array.tracker = serde_json::from_value(json!({
        "mode": "dual-axis",
        "maxRotationDeg": 80,
        "minElevationDeg": 5,
    }))
    .expect("a tracker reads");
    assert_eq!(sim::panels_above_axis_m(&sim::PvArray::from(&array)), 0.0);
    array.tracker = TrackerConfig::Fixed {
        tilt_deg: 25.0,
        surface_azimuth_deg: 180.0,
    };
    assert_eq!(sim::panels_above_axis_m(&sim::PvArray::from(&array)), 0.0);
}

/// TEK rule 1 keys the tiers to the lowest panel edge. The example's fixed rows stand on their
/// lower edge at 2.6 m. Turned into a tracker with a 60 degree stop, the same rows dip to
/// 2.6 - 3.524 sin 60 / 2, about 1.07 m, and a tomato reaches past them
#[test]
fn the_canopy_tier_and_the_panel_shading_read_the_lowest_panel_edge() {
    let mut arrays = plot().arrays;
    let tomato = crop("tomato");
    let bean = crop("bean-pole");
    let walnut = crop("black-walnut");
    let bed = bed_fixture();

    assert_eq!(assign_canopy_tier(tomato, &arrays), CanopyTier::Shrub);
    assert!(!space_stage(tomato, &bed, &arrays, 5.0).shades_panels);
    // 2.5 m tall, short of the 2.6 m edge and past 85 percent of it
    assert_eq!(assign_canopy_tier(bean, &arrays), CanopyTier::MidCanopy);
    assert!(space_stage(bean, &bed, &arrays, 5.0).shades_panels);
    assert_eq!(assign_canopy_tier(walnut, &arrays), CanopyTier::Overstory);
    // no array, no clearance to reach
    assert_eq!(assign_canopy_tier(walnut, &[]), CanopyTier::MidCanopy);
    assert!(!space_stage(walnut, &bed, &[], 5.0).shades_panels);

    arrays[0].tracker = serde_json::from_value(json!({
        "mode": "single-axis-horizontal-ns",
        "axisTiltDeg": 0,
        "axisAzimuthDeg": 180,
        "maxRotationDeg": 60,
        "backtracking": true,
    }))
    .expect("a tracker reads");
    assert_eq!(assign_canopy_tier(tomato, &arrays), CanopyTier::Overstory);
    assert!(space_stage(tomato, &bed, &arrays, 5.0).shades_panels);
}

// The interactions stage

#[test]
fn a_rule_effect_weights_a_at_one_and_b_at_six_tenths_and_turns_a_harm_into_a_penalty() {
    assert_eq!(grade_weight(ScorableGrade::A), 1.0);
    assert_eq!(grade_weight(ScorableGrade::B), 0.6);
    let harmful = |rule: &ScorableCompanionRule| ScorableCompanionRule {
        valence: Valence::Negative,
        ..rule.clone()
    };

    // grade A, an LER of 1.22 to 1.32: 0.27 above 1 at the midpoint, and 0.25 of competition
    let ler = scorable("ler-cereal-legume");
    assert_eq!(
        (ler.grade, ler.valence),
        (ScorableGrade::A, Valence::Positive)
    );
    let RuleEffect { bonus, penalty } = rule_effect(ler);
    assert_close(bonus, 0.27);
    assert_close(penalty, 0.25);
    let RuleEffect { bonus, penalty } = rule_effect(&harmful(ler));
    assert_eq!(bonus, 0.0);
    assert_close(penalty, 0.27 + 0.25);

    // grade B, an LER of 1.1 to 1.3: 0.2 above 1 and 0.3 of competition, each at 0.6
    let sisters = scorable("three-sisters-root-foraging");
    assert_eq!(sisters.grade, ScorableGrade::B);
    let RuleEffect { bonus, penalty } = rule_effect(sisters);
    assert_close(bonus, 0.2 * 0.6);
    assert_close(penalty, 0.3 * 0.6);
    let RuleEffect { bonus, penalty } = rule_effect(&harmful(sisters));
    assert_eq!(bonus, 0.0);
    assert_close(penalty, 0.2 * 0.6 + 0.3 * 0.6);
}

#[test]
fn a_clean_history_violates_no_rotation() {
    let rotation = &companions().rotation;
    let tomato = crop("tomato");
    let empty = history(&[]);
    assert_eq!(
        rotation_violation(&context(tomato, &[], &empty, &catalog_family), rotation),
        None
    );
    let other_families = history(&[(1, &["kale"]), (2, &["bean-bush", "basil"])]);
    assert_eq!(
        rotation_violation(
            &context(tomato, &[], &other_families, &catalog_family),
            rotation
        ),
        None
    );
    // a family with no constraint never violates one
    let sweet_corn = history(&[(1, &["sweet-corn"])]);
    assert_eq!(
        rotation_violation(
            &context(crop("sweet-corn"), &[], &sweet_corn, &catalog_family),
            rotation
        ),
        None
    );
}

/// The Solanaceae wilts want 3 years. Tomato in season 1 with the history known to season 2 is
/// planted in season 3, a gap of 2, and known to season 3 it's planted in season 4, a gap of 3
#[test]
fn a_family_back_too_soon_violates_its_rotation() {
    let rotation = &companions().rotation;
    let tomato = crop("tomato");
    let last_season = history(&[(1, &["tomato"])]);
    let violation = rotation_violation(&context(tomato, &[], &last_season, &no_family), rotation)
        .expect("tomato after tomato breaks the rotation");
    assert_eq!(violation.id, "rotation-solanaceae-wilt");
    assert!(violation.pathogen.contains("Verticillium"));

    let two_years = history(&[(1, &["tomato"]), (2, &[])]);
    assert!(rotation_violation(&context(tomato, &[], &two_years, &no_family), rotation).is_some());
    let three_years = history(&[(1, &["tomato"]), (3, &[])]);
    assert_eq!(
        rotation_violation(&context(tomato, &[], &three_years, &no_family), rotation),
        None
    );
}

/// White rot's sclerotia outlive any interval, so an allium that ever grew in the bed rules out
/// every allium after it
#[test]
fn an_ineffective_rotation_excludes_its_family_for_good() {
    let rotation = &companions().rotation;
    let long_ago = history(&[(1, &["onion-bulb"]), (40, &[])]);
    let violation = rotation_violation(
        &context(crop("garlic"), &[], &long_ago, &catalog_family),
        rotation,
    )
    .expect("garlic after onion, however long after, meets white rot");
    assert_eq!(violation.id, "rotation-allium-white-rot");
    assert!(!violation.rotation_effective);
    assert_eq!(violation.min_interval_years, None);
}

/// The constraint binds a family and the history holds ids, so a potato last season stops a
/// tomato only through `family_of`. Without it the two read as a clean rotation
#[test]
fn a_family_grown_under_another_crop_id_counts() {
    let rotation = &companions().rotation;
    let tomato = crop("tomato");
    let potato = history(&[(1, &["potato"])]);
    let violation = rotation_violation(&context(tomato, &[], &potato, &catalog_family), rotation)
        .expect("tomato after potato breaks the rotation");
    assert_eq!(violation.id, "rotation-solanaceae-wilt");
    assert_eq!(
        rotation_violation(&context(tomato, &[], &potato, &no_family), rotation),
        None
    );
}

#[test]
fn the_stage_refuses_a_rotation_violation_with_the_pathogen_in_its_sentence() {
    let rules = partitioned();
    let rotation = &companions().rotation;
    let stage = |candidate: &str, earlier: &str| {
        let seasons = history(&[(1, &[earlier])]);
        let outcome = interactions_stage(
            &context(crop(candidate), &[], &seasons, &catalog_family),
            &rules.scorable,
            &rules.experimental,
            &rules.folklore,
            rotation,
        );
        assert!(!outcome.passed);
        assert_eq!((outcome.bonus, outcome.penalty), (0.0, 0.0));
        assert!(outcome.applied.is_empty());
        outcome.limiting.expect("a violation says why")
    };

    let wilt = stage("tomato", "tomato");
    assert_eq!(
        wilt,
        LimitingFactor {
            stage: PipelineStage::Interactions,
            cause: LimitingFactorKind::Rotation {
                pathogen: "Verticillium and Fusarium wilts, early blight, bacterial canker"
                    .to_owned(),
            },
            membership: 0.0,
            explanation: "Verticillium and Fusarium wilts, early blight, bacterial canker needs a 3 year gap between plantings of this family in the same bed".to_owned(),
        }
    );
    let white_rot = stage("garlic", "garlic");
    assert_eq!(
        white_rot.explanation,
        "Sclerotium cepivorum (white rot) persists 20 to 40 years and no rotation interval works. Exclusion only: clean sets, clean tools, no soil movement. Experimentally, diallyl disulfide germination stimulants deplete sclerotia in the absence of a host"
    );
}

/// `pipeline.test.ts`'s case: push-pull was measured on smallholder fields, and its scope says so
#[test]
fn a_rule_applies_only_at_a_scale_its_scope_names() {
    let push_pull = scorable("desmodium-interception");
    let empty = history(&[]);
    let selected = [crop("desmodium")];
    let mut field = context(crop("sweet-corn"), &selected, &empty, &no_family);
    assert!(!rule_applies_in_context(push_pull, &field));
    field.scale = PlantingScale::Field;
    assert!(rule_applies_in_context(push_pull, &field));
}

/// No rule in the data names a climate, so a copy of one names one
#[test]
fn a_rule_applies_only_in_a_climate_its_scope_names() {
    let mut climate_bound = scorable("corn-supports-pole-bean").clone();
    let empty = history(&[]);
    let selected = [crop("sweet-corn")];
    let mut bed = context(crop("bean-pole"), &selected, &empty, &no_family);
    assert!(rule_applies_in_context(&climate_bound, &bed));
    climate_bound.scope.valid_koppen_codes = Some(vec!["Cfa".to_owned(), "Aw".to_owned()]);
    assert!(!rule_applies_in_context(&climate_bound, &bed));
    bed.koppen_code = "Cfa";
    assert!(rule_applies_in_context(&climate_bound, &bed));
}

/// A rule acts on its object, and a mutual one on its subject as well. Corn holds up a pole bean
/// and not the other way, the three sisters' root foraging works both ways, and the cereal and
/// legume LER rule resolves both ends through the functional groups
#[test]
fn a_rule_applies_only_to_a_candidate_at_its_receiving_end() {
    let empty = history(&[]);
    let corn = crop("sweet-corn");
    let bean = crop("bean-pole");
    let beside_corn = [corn];
    let beside_bean = [bean];
    let bean_by_corn = context(bean, &beside_corn, &empty, &no_family);
    let corn_by_bean = context(corn, &beside_bean, &empty, &no_family);

    let supports = scorable("corn-supports-pole-bean");
    assert!(rule_applies_in_context(supports, &bean_by_corn));
    assert!(!rule_applies_in_context(supports, &corn_by_bean));
    let sisters = scorable("three-sisters-root-foraging");
    assert!(rule_applies_in_context(sisters, &bean_by_corn));
    assert!(rule_applies_in_context(sisters, &corn_by_bean));
    let ler = scorable("ler-cereal-legume");
    let beside_bush_bean = [crop("bean-bush")];
    assert!(rule_applies_in_context(
        ler,
        &context(corn, &beside_bush_bean, &empty, &no_family)
    ));

    // and a folklore rule answers the same question, through the union
    let basil_rule = companions()
        .rules
        .iter()
        .find(|rule| rule.core().id() == "basil-improves-tomato-flavor")
        .expect("the folklore rule ships");
    assert!(matches!(basil_rule, CompanionRule::Folklore(_)));
    let beside_basil = [crop("basil")];
    let beside_tomato = [crop("tomato")];
    assert!(rule_applies_in_context(
        basil_rule.core(),
        &context(crop("tomato"), &beside_basil, &empty, &no_family)
    ));
    assert!(!rule_applies_in_context(
        basil_rule.core(),
        &context(crop("basil"), &beside_tomato, &empty, &no_family)
    ));
}

/// The providing end has to be in the bed: a pole bean alone, or beside a tomato, has no corn
#[test]
fn a_rule_applies_only_beside_a_crop_at_its_providing_end() {
    let supports = scorable("corn-supports-pole-bean");
    let empty = history(&[]);
    let bean = crop("bean-pole");
    assert!(!rule_applies_in_context(
        supports,
        &context(bean, &[], &empty, &no_family)
    ));
    let beside_tomato = [crop("tomato")];
    assert!(!rule_applies_in_context(
        supports,
        &context(bean, &beside_tomato, &empty, &no_family)
    ));
    let beside_both = [crop("tomato"), crop("sweet-corn")];
    assert!(rule_applies_in_context(
        supports,
        &context(bean, &beside_both, &empty, &no_family)
    ));
}

/// Sweet corn beside spring wheat is two cereals and no legume. A mutual rule pairs its two ends,
/// so the cereal and legume LER rule doesn't fire, nothing else does, and the bed costs the shared
/// family's tenth alone. Two legumes don't fire it either
#[test]
fn a_mutual_rule_never_fires_for_two_crops_at_the_same_end() {
    let rules = partitioned();
    let empty = history(&[]);
    let ler = scorable("ler-cereal-legume");
    let beside_wheat = [crop("wheat-spring")];
    let corn_by_wheat = context(crop("sweet-corn"), &beside_wheat, &empty, &catalog_family);
    assert!(!rule_applies_in_context(ler, &corn_by_wheat));
    let outcome = interactions_stage(
        &corn_by_wheat,
        &rules.scorable,
        &rules.experimental,
        &rules.folklore,
        &companions().rotation,
    );
    assert!(outcome.applied.is_empty());
    assert_eq!((outcome.bonus, outcome.penalty), (0.0, 0.1));
    let beside_lentil = [crop("lentil")];
    assert!(!rule_applies_in_context(
        ler,
        &context(crop("bean-bush"), &beside_lentil, &empty, &no_family)
    ));
}

/// Corn beside a bush bean has a crop at each end, so the LER rule fires with corn as the
/// candidate and with the bean as the candidate. The bean draws nothing else, so its bonus and
/// penalty are the rule's own, 0.27 and 0.25 at grade A
#[test]
fn a_mutual_rule_fires_for_a_crop_at_each_end() {
    let rules = partitioned();
    let empty = history(&[]);
    let ler = scorable("ler-cereal-legume");
    let corn = crop("sweet-corn");
    let bean = crop("bean-bush");
    let beside_bean = [bean];
    let beside_corn = [corn];
    let stage = |candidate: &Crop, selected: &[&Crop]| {
        interactions_stage(
            &context(candidate, selected, &empty, &catalog_family),
            &rules.scorable,
            &rules.experimental,
            &rules.folklore,
            &companions().rotation,
        )
    };

    let corn_by_bean = stage(corn, &beside_bean);
    assert!(corn_by_bean.applied.contains(&ler));
    assert!(corn_by_bean.bonus > 0.0);
    let bean_by_corn = stage(bean, &beside_corn);
    assert_eq!(bean_by_corn.applied, [ler]);
    let effect = rule_effect(ler);
    assert_eq!(
        (bean_by_corn.bonus, bean_by_corn.penalty),
        (effect.bonus, effect.penalty)
    );
    assert_close(effect.bonus, 0.27);
    assert_close(effect.penalty, 0.25);
}

/// Corn beside corn is one crop, and no crop partners itself. The LER rule asks for a legume
/// beside it, and a copy of the rule whose two ends could both name a cereal still asks for a
/// second crop: it fires for corn beside spring wheat and not for corn beside corn
#[test]
fn a_crop_is_never_its_own_partner_in_a_mutual_rule() {
    let rules = partitioned();
    let empty = history(&[]);
    let corn = crop("sweet-corn");
    let beside_itself = [corn];
    let corn_by_corn = context(corn, &beside_itself, &empty, &catalog_family);
    assert!(!rule_applies_in_context(
        scorable("ler-cereal-legume"),
        &corn_by_corn
    ));
    let outcome = interactions_stage(
        &corn_by_corn,
        &rules.scorable,
        &rules.experimental,
        &rules.folklore,
        &companions().rotation,
    );
    assert!(outcome.applied.is_empty());
    assert_eq!(
        (outcome.bonus, outcome.penalty, outcome.limiting),
        (0.0, 0.0, None)
    );

    // the cereals to the heavy feeders, and Poaceae is both
    let mut cereal_and_feeder = scorable("ler-cereal-legume").clone();
    cereal_and_feeder.subject_ref = "cereal".to_owned();
    cereal_and_feeder.object_ref = "heavy-feeder".to_owned();
    assert!(!rule_applies_in_context(&cereal_and_feeder, &corn_by_corn));
    let beside_wheat = [crop("wheat-spring")];
    assert!(rule_applies_in_context(
        &cereal_and_feeder,
        &context(corn, &beside_wheat, &empty, &catalog_family)
    ));
}

/// A sweet pepper beside a tomato fires no scorable rule, so the penalty is the clash's 0.1
/// alone. The candidate listed among the bed's own crops is no clash with itself
#[test]
fn a_crop_of_the_candidates_family_in_the_bed_costs_a_tenth_and_says_why() {
    let rules = partitioned();
    let rotation = &companions().rotation;
    let empty = history(&[]);
    let tomato = crop("tomato");
    let beside_pepper = [crop("pepper-sweet")];
    let outcome = interactions_stage(
        &context(tomato, &beside_pepper, &empty, &catalog_family),
        &rules.scorable,
        &rules.experimental,
        &rules.folklore,
        rotation,
    );
    assert!(outcome.passed);
    assert!(outcome.applied.is_empty());
    assert_eq!((outcome.bonus, outcome.penalty), (0.0, 0.1));
    assert_eq!(
        outcome.limiting,
        Some(LimitingFactor {
            stage: PipelineStage::Interactions,
            cause: LimitingFactorKind::SharedPestOrPathogen {
                with_crop_id: "pepper-sweet".to_owned(),
            },
            membership: 0.8,
            explanation:
                "Shares a family, and therefore pests and soil-borne pathogens, with sweet pepper"
                    .to_owned(),
        })
    );
    // the C, D and E rules pass through untouched, for the panels
    assert_eq!(
        (outcome.experimental.len(), outcome.folklore.len()),
        (6, 13)
    );

    let beside_itself = [tomato];
    let alone = interactions_stage(
        &context(tomato, &beside_itself, &empty, &catalog_family),
        &rules.scorable,
        &rules.experimental,
        &rules.folklore,
        rotation,
    );
    assert_eq!((alone.penalty, alone.limiting), (0.0, None));
}

/// Sweet corn between two beans draws four rules: the cereal and legume LER (A, 0.27), the three
/// sisters (B, 0.12) and the two legume nitrogen rules (B, 0.65 and 0.9 from 1, so 0.39 and
/// 0.54). The bonus stops at the cap and the penalties all count
#[test]
fn the_bonus_stops_at_its_cap_and_every_penalty_counts() {
    let rules = partitioned();
    let empty = history(&[]);
    let beside_beans = [crop("bean-pole"), crop("bean-bush")];
    let outcome = interactions_stage(
        &context(crop("sweet-corn"), &beside_beans, &empty, &catalog_family),
        &rules.scorable,
        &rules.experimental,
        &rules.folklore,
        &companions().rotation,
    );
    let applied: Vec<&str> = outcome
        .applied
        .iter()
        .map(|rule| rule.id.as_str())
        .collect();
    assert_eq!(
        applied,
        [
            "ler-cereal-legume",
            "three-sisters-root-foraging",
            "legume-residual-nitrogen",
            "legume-same-season-transfer",
        ]
    );
    assert_eq!(outcome.bonus, MAX_INTERACTION_BONUS);
    assert_close(outcome.penalty, 0.25 + 0.3 * 0.6 + 0.0 + 0.1 * 0.6);
    assert_eq!(outcome.limiting, None);
}
