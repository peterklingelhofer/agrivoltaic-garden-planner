//! The recommendation pipeline held to the TypeScript it was ported from.
//!
//! Every case of the five TypeScript test files is here one to one, under the same name and in the
//! same order: `src/recommend/pipeline.test.ts` (where the ranking's own cases live too, since
//! `stages/rank.ts` has no test file of its own), `src/recommend/wildlife.test.ts`,
//! `src/recommend/surroundings.test.ts`, and the last two cases of `calendar.test.ts`'s
//! `determinism` block, which reach `src/recommend/auto.ts` and which the calendar's port left for
//! this module. `auto.ts` has no test file, and `design-runner.test.ts` never calls `planBed`.
//! After them come `plan_bed` over the example plot's beds with the fixture site, then cases for
//! what no TypeScript case checks: the weights and their claim, the score's arithmetic, each
//! tie-break of the ranking, the JSON a recommendation writes, the tier-C caveat, the preference
//! term, the supporting rules, the native ranges' three answers and the surroundings' sentences.
//!
//! The crops come from `data/crops.resolved.json`, the companion rules from
//! `data/companions.resolved.json`, the native ranges from `data/native-ranges.resolved.json`, and
//! the site, the example plot and the baked bed light from `tests/fixtures/`, all read with
//! `include_str!` because the library never reads a file. The testkit's builders and the sites the
//! tests build inline are built here from the same figures

use std::collections::BTreeMap;
use std::sync::OnceLock;

use agv_agro::calendar::{CalendarFeasibility, SeasonShortfall};
use agv_agro::cited::{cited_derived, Cited, DataTier};
use agv_agro::laub::{laub_curve, LaubCropGroup};
use agv_agro::recommend::{
    answers_in_force, asks_anything, auto_recommend, calendar_confidence, default_weights,
    drawn_phrase, family_lookup, is_native_in, limiting_of, no_wildlife_preference, plan_bed, rank,
    run_recommendation_pipeline, score, score_of, shaded_by_surroundings, surroundings_claim,
    surroundings_in_force, surroundings_note, surroundings_shade, surroundings_share,
    verdict_order, weights_claim, wildlife_match, AutoRecommendInput, CropPlan, NativeRanges,
    PipelineInput, ResolvedNativeRanges, ScoreWeights, SiteExposure, SurroundingsAnswers,
    WildlifePreference, COMFORTABLE_SLACK_DAYS, DEFAULT_TARGET_YEAR, INDOOR_START_CONFIDENCE,
    MARGINAL_SCORE, NO_THERMAL_CONFIDENCE, TIGHT_FIT_CONFIDENCE,
};
use agv_agro::shade_response::{
    estimate_yield, laub_central_relative_yield, laub_relative_yield, YieldCaveatCode,
};
use agv_agro::stages::{
    chill_gate, climate_gate, hardiness_gate, interactions_stage, light_gate, rotation_violation,
    season_gdd_gate, shade_benefit_bonus, site_extreme_min_c, soil_water_stage, space_stage,
    InteractionContext,
};
use agv_agro::types::ExceedancePercentile::{P20, P50};
use agv_agro::types::{
    partition_companion_rules, Bed, BedLight, CompanionRule, Crop, CropRecommendation,
    CropTaxonomy, EcocropParameter, FullSunYield, GardenPlot, IrrigationMethod, LightHomogeneity,
    LimitingFactor, LimitingFactorKind, Obstruction, PartitionedCompanionRules, PipelineStage,
    PlantingScale, Polygon2D, RasterQuality, RecommendationSet, RecommendationVerdict,
    ResolvedCompanions, ScorableCompanionRule, ScoreBreakdown, SeasonLight, Site, SkySubdivision,
};
use agv_agro::{interval, UncertaintySource};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const COMPANIONS: &str = include_str!("../../../data/companions.resolved.json");
const NATIVE_RANGES: &str = include_str!("../../../data/native-ranges.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");
const PLOT: &str = include_str!("fixtures/plot.json");
const BED_LIGHT: &str = include_str!("fixtures/bed-light.json");
const SEASON_LIGHT: &str = include_str!("fixtures/season-light.json");

// The shipped data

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

/// `loadCompanionRules()`, `loadRotationConstraints()` and `FUNCTIONAL_GROUPS`, from the resolved
/// document they're all written to
fn companions() -> &'static ResolvedCompanions {
    static COMPANION_DOCUMENT: OnceLock<ResolvedCompanions> = OnceLock::new();
    COMPANION_DOCUMENT.get_or_init(|| {
        serde_json::from_str(COMPANIONS)
            .expect("data/companions.resolved.json reads as the resolved companions")
    })
}

/// `NATIVE_RANGES`, from the resolved document
fn native_ranges() -> &'static NativeRanges {
    static RANGES: OnceLock<NativeRanges> = OnceLock::new();
    RANGES.get_or_init(|| {
        serde_json::from_str::<ResolvedNativeRanges>(NATIVE_RANGES)
            .expect("data/native-ranges.resolved.json reads as the resolved native ranges")
            .ranges
    })
}

/// `need(catalog, id)` from the test files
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

/// `outcome.verdict`
fn verdict_of(outcome: &RecommendationVerdict) -> &'static str {
    match outcome {
        RecommendationVerdict::Recommended { .. } => "recommended",
        RecommendationVerdict::Marginal { .. } => "marginal",
        RecommendationVerdict::Excluded { .. } => "excluded",
    }
}

/// `outcome.score`, for a verdict that carries one
fn score_in(outcome: &RecommendationVerdict) -> Option<&ScoreBreakdown> {
    match outcome {
        RecommendationVerdict::Recommended { score, .. }
        | RecommendationVerdict::Marginal { score, .. } => Some(score),
        RecommendationVerdict::Excluded { .. } => None,
    }
}

/// `expect(actual).toBeCloseTo(expected, digits)`: closer than half of ten to the minus `digits`
fn close_to(actual: f64, expected: f64, digits: i32) -> bool {
    (actual - expected).abs() < 10f64.powi(-digits) / 2.0
}

/// A record's tier, as `crop.light.dliMinMolM2Day.tier` reads it. The catalog types every light
/// threshold as a sourced record
fn tier_of(record: &Cited<f64>) -> DataTier {
    match record {
        Cited::Verbatim { tier, .. }
        | Cited::Derived { tier, .. }
        | Cited::Inferred { tier, .. }
        | Cited::Computed { tier, .. } => *tier,
        Cited::Unsourced { .. } => panic!("a light threshold is never unsourced"),
    }
}

// The testkit's site, bed, plot and bed light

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

/// `seasonAtEveryLevel(base4C, base10C)` of the testkit: the same degree-days at every frost risk
fn season_at_every_level(base_4c: impl Into<f64>, base_10c: impl Into<f64>) -> Value {
    let season = json!({ "base4C": base_4c.into(), "base10C": base_10c.into() });
    json!({ "10": season, "20": season, "30": season, "40": season, "50": season })
}

/// `{ ...siteFixture().waterLimitation, index, limited: true }`
fn water_limited(index: f64) -> Value {
    spread(
        site_json()["waterLimitation"].clone(),
        json!({ "index": index, "limited": true }),
    )
}

/// `bedFixture(id, { plantings })` from the testkit: 4 by 3 m of loam on drip, 1.5 m of soil,
/// raised 0.3 m
fn bed_fixture(id: &str, plantings: Vec<Value>) -> Bed {
    serde_json::from_value(json!({
        "id": id,
        "label": id,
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
        "plantings": plantings,
    }))
    .expect("the testkit's bed reads")
}

/// One target-crop planting of `crop_id` in `bed_id`, as the tests write them out
fn planting(bed_id: &str, crop_id: &str) -> Value {
    json!({
        "id": format!("{bed_id}:{crop_id}:100"),
        "bedId": bed_id,
        "cropId": crop_id,
        "cultivarId": null,
        "role": "target-crop",
        "tier": "mid-canopy",
        "sowDay": 100,
        "harvestStartDay": 200,
        "harvestEndDay": 260,
        "plantCount": 4,
    })
}

/// `plotFixture(beds)` from the testkit: a 20 m square on grass with no arrays and nothing drawn
fn plot_fixture(beds: Vec<Bed>) -> GardenPlot {
    serde_json::from_value(json!({
        "id": "test-plot",
        "siteId": "test-site",
        "label": "Test plot",
        "boundary": {
            "exterior": [
                { "xM": 0, "yM": 0 },
                { "xM": 20, "yM": 0 },
                { "xM": 20, "yM": 20 },
                { "xM": 0, "yM": 20 },
            ],
            "holes": [],
        },
        "northOffsetDeg": 0,
        "originOffsetM": { "xM": 0, "yM": 0 },
        "beds": beds,
        "arrays": [],
        "obstructions": [],
        "groundCover": "grass",
    }))
    .expect("the testkit's plot reads")
}

/// The testkit's temperate open-sky shape, peaking at 36 in July
const SUMMER_SHAPE: [f64; 12] = [
    4.0, 7.0, 12.0, 20.0, 28.0, 34.0, 36.0, 32.0, 24.0, 14.0, 6.0, 3.0,
];

/// `bedLightFixture(bedId, rsr, peakDli)`: the open-sky shape scaled to `peak`, and every
/// under-array month the open sky's times one minus `rsr`, all of it from the bake
fn bed_light_fixture(bed_id: &str, rsr: f64, peak: f64) -> BedLight {
    let open = SUMMER_SHAPE.map(|value| (value / 36.0) * peak);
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

/// `bedLightFixture(bedId, rsr)` at the default peak of 36
fn light(bed_id: &str, rsr: f64) -> BedLight {
    bed_light_fixture(bed_id, rsr, 36.0)
}

/// `tests/fixtures/bed-light.json`, a bake's light, given to the bed named
fn baked_light(bed_id: &str) -> BedLight {
    BedLight {
        bed_id: bed_id.to_owned(),
        ..serde_json::from_str(BED_LIGHT).expect("bed-light.json reads as a BedLight")
    }
}

/// The pipeline input every end-to-end case of `pipeline.test.ts` builds: the shipped catalog and
/// rules, the 20 percent frost level, the default weights, no preferred crop and no wildlife answer
fn pipeline_input<'a>(
    site: &'a Site,
    plot: &'a GardenPlot,
    bed_light: &'a [BedLight],
) -> PipelineInput<'a> {
    PipelineInput {
        site,
        plot,
        bed_light,
        catalog: catalog(),
        companion_rules: &companions().rules,
        rotation_constraints: &companions().rotation,
        functional_groups: &companions().functional_groups,
        frost_percentile: P20,
        weights: default_weights(),
        preferred_crop_ids: &[],
        wildlife: None,
        native_ranges: native_ranges(),
    }
}

fn run(site: &Site, plot: &GardenPlot, bed_light: &[BedLight]) -> Vec<RecommendationSet> {
    run_recommendation_pipeline(&pipeline_input(site, plot, bed_light))
}

/// `{ site, plot, bedLight, catalog, companionRules, rotationConstraints }`, the `autoRecommend`
/// input with every optional field left out
fn auto_input<'a>(
    site: &'a Site,
    plot: &'a GardenPlot,
    bed_light: &'a [BedLight],
) -> AutoRecommendInput<'a> {
    AutoRecommendInput {
        site,
        plot,
        bed_light,
        catalog: catalog(),
        companion_rules: &companions().rules,
        rotation_constraints: &companions().rotation,
        functional_groups: &companions().functional_groups,
        frost_percentile: None,
        weights: None,
        preferred_crop_ids: &[],
        wildlife: None,
        native_ranges: native_ranges(),
    }
}

/// The one set a single-bed run returns
fn only_set(sets: &[RecommendationSet]) -> &RecommendationSet {
    assert_eq!(sets.len(), 1, "one bed, one set");
    &sets[0]
}

fn entry_for<'a>(set: &'a RecommendationSet, crop_id: &str) -> &'a CropRecommendation {
    set.ranked
        .iter()
        .find(|entry| entry.crop_id == crop_id)
        .unwrap_or_else(|| panic!("{crop_id} isn't in the ranked set"))
}

#[test]
fn the_testkits_bed_light_is_the_baked_fixture() {
    // `bed-light.json` is `bedLightFixture('bed-a', 0.72)`, so a case that builds its light and one
    // that reads the fixture read the same figures
    assert_eq!(light("bed-a", 0.72), baked_light("bed-a"));
}

// pipeline.test.ts

/// `SHADED` from the test file. Only `cumulative_rsr` is read by the bonus, which is the axis it's
/// scaled on, so the rest is `season-light.json`'s
fn shaded() -> SeasonLight {
    SeasonLight {
        cumulative_rsr: 0.4,
        ..serde_json::from_str(SEASON_LIGHT).expect("season-light.json reads as a SeasonLight")
    }
}

mod stage_1_hard_climate_gate {
    use super::*;

    #[test]
    fn gates_perennials_on_hardiness_and_leaves_annuals_alone() {
        let cold = site_with(vec![json!({
            "hardiness": [{ "scheme": "usda-2023", "extremeMinTempC": -40, "zoneLabel": "3a" }],
        })]);
        assert!(!hardiness_gate(need("fig"), &cold).passed);
        // an annual is never excluded by winter minimum: that is a category error
        assert!(hardiness_gate(need("tomato"), &cold).passed);
    }

    #[test]
    fn gates_a_canadian_site_on_its_measured_winter_minimum_alone_with_its_nrcan_zone_left_out() {
        // Toronto: NRCan 7a beside a reanalysis-derived -24 C, which is USDA 5b. Reading the
        // index zone as if it were a USDA one would let a fig through
        let toronto = site_with(vec![json!({
            "hardiness": [
                { "scheme": "usda-2023", "extremeMinTempC": -24, "zoneLabel": "5b" },
                { "scheme": "nrcan", "zoneLabel": "7a", "indexTerms": [] },
            ],
        })]);
        assert!(close_to(site_extreme_min_c(&toronto), -24.0, 6));
        let outcome = hardiness_gate(need("fig"), &toronto);
        assert!(!outcome.passed);
        let limiting = outcome.limiting.expect("the refusal names its cause");
        assert!(
            limiting.explanation.contains("-24.0 C"),
            "{}",
            limiting.explanation
        );
    }

    #[test]
    fn reads_no_temperature_at_all_from_a_site_rated_only_by_composite_index() {
        let index_only = site_with(vec![json!({
            "hardiness": [{ "scheme": "nrcan", "zoneLabel": "7a", "indexTerms": [] }],
        })]);
        assert_eq!(site_extreme_min_c(&index_only), 0.0);
    }

    #[test]
    fn gates_deciduous_fruit_on_chill_compared_like_with_like() {
        let mild = site_with(vec![json!({
            "chill": spread(site_json()["chill"].clone(), json!({ "chillingHours": 200 })),
        })]);
        let outcome = chill_gate(need("cherry-sour"), &mild);
        assert!(!outcome.passed);
        let limiting = outcome.limiting.expect("the refusal names its cause");
        assert_eq!(limiting.cause, LimitingFactorKind::Chill);
        assert!(
            limiting.explanation.contains("chilling hours"),
            "{}",
            limiting.explanation
        );
    }

    #[test]
    fn gates_annuals_on_season_degree_days() {
        let short = site_with(vec![json!({
            "seasonGdd": season_at_every_level(400, 200),
        })]);
        let outcome = season_gdd_gate(need("watermelon"), &short, P20);
        assert!(!outcome.passed);
        assert_eq!(
            outcome.limiting.map(|limiting| limiting.cause),
            Some(LimitingFactorKind::SeasonGdd)
        );
    }

    #[test]
    fn always_attaches_a_limiting_factor_to_a_failure() {
        let hostile = site_with(vec![json!({
            "seasonGdd": season_at_every_level(10, 10),
        })]);
        for crop in catalog() {
            let outcome = climate_gate(crop, &hostile, P20);
            if !outcome.passed {
                assert!(outcome.limiting.is_some(), "{}", crop.id);
            }
        }
    }
}

mod stage_2_light_gate {
    use super::*;

    #[test]
    fn excludes_a_crop_whose_own_window_falls_below_its_minimum_dli() {
        let outcome = light_gate(need("tomato"), &light("bed-a", 0.8), &site_fixture(), P20);
        assert!(!outcome.passed);
        let limiting = outcome.limiting.expect("the refusal names its cause");
        assert_eq!(kind(&limiting.cause), "dli-minimum");
    }

    #[test]
    fn excludes_corn_well_before_it_excludes_lettuce() {
        let bed = light("bed-a", 0.35);
        let site = site_fixture();
        assert!(!light_gate(need("sweet-corn"), &bed, &site, P20).passed);
        assert!(light_gate(need("lettuce-leaf"), &bed, &site, P20).passed);
    }

    #[test]
    fn reports_the_maximum_design_rsr_as_the_limiting_factor_when_light_alone_is_adequate() {
        let outcome = light_gate(
            need("sweet-corn"),
            &bed_light_fixture("bed-a", 0.3, 90.0),
            &site_fixture(),
            P20,
        );
        assert!(!outcome.passed);
        let limiting = outcome.limiting.expect("the refusal names its cause");
        assert_eq!(kind(&limiting.cause), "max-design-rsr");
    }

    #[test]
    fn computes_season_cumulative_rsr_against_the_crop_window_with_the_annual_mean_left_out() {
        let lettuce = need("lettuce-leaf");
        let outcome = light_gate(lettuce, &light("bed-a", 0.25), &site_fixture(), P20);
        assert!(close_to(outcome.light.cumulative_rsr, 0.25, 5));
        assert_eq!(outcome.light.window, lettuce.window);
    }

    #[test]
    fn gives_no_shade_benefit_bonus_unless_the_site_is_water_limited() {
        let lettuce = need("lettuce-leaf");
        assert!(lettuce.light.shade_benefiting_when_water_limited);
        let temperate = site_with(vec![json!({ "heatDaysAbove30C": 80 })]);
        assert_eq!(shade_benefit_bonus(lettuce, &temperate, &shaded()), 0.0);
        let dry = site_with(vec![json!({
            "heatDaysAbove30C": 80,
            "waterLimitation": water_limited(0.7),
        })]);
        assert!(shade_benefit_bonus(lettuce, &dry, &shaded()) > 0.0);
    }

    #[test]
    fn gives_no_shade_benefit_bonus_without_heat_days_even_when_water_limited() {
        let cool = site_with(vec![json!({
            "heatDaysAbove30C": 5,
            "waterLimitation": water_limited(0.7),
        })]);
        assert_eq!(
            shade_benefit_bonus(need("lettuce-leaf"), &cool, &shaded()),
            0.0
        );
    }
}

mod stage_5_interactions {
    use super::*;

    /// `familyOf: () => null`
    fn no_family(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn treats_rotation_as_a_hard_constraint() {
        let tomato = need("tomato");
        let history = BTreeMap::from([(0, vec![tomato.id.clone()])]);
        let context = InteractionContext {
            candidate: tomato,
            selected: &[],
            history_by_year: &history,
            family_of: &no_family,
            koppen_code: "Dfa",
            scale: PlantingScale::Bed,
            functional_groups: &companions().functional_groups,
        };
        let violation =
            rotation_violation(&context, &companions().rotation).expect("tomato after tomato");
        assert!(
            violation.pathogen.contains("Verticillium"),
            "{}",
            violation.pathogen
        );
    }

    #[test]
    fn never_offers_a_rotation_interval_for_allium_white_rot() {
        let white_rot = companions()
            .rotation
            .iter()
            .find(|entry| entry.group_ref == "Amaryllidaceae")
            .expect("the allium constraint is in the table");
        assert!(!white_rot.rotation_effective);
        assert_eq!(white_rot.min_interval_years, None);
    }

    #[test]
    fn lets_no_grade_c_d_or_e_rule_reach_the_score() {
        // the grade C rules and the grade D and E rules, the two lists the test file filters out
        let PartitionedCompanionRules {
            experimental,
            folklore,
            ..
        } = partition_companion_rules(&companions().rules);
        let history = BTreeMap::new();
        let selected = [need("basil")];
        let context = InteractionContext {
            candidate: need("tomato"),
            selected: &selected,
            history_by_year: &history,
            family_of: &no_family,
            koppen_code: "Dfa",
            scale: PlantingScale::Bed,
            functional_groups: &companions().functional_groups,
        };
        let outcome = interactions_stage(&context, &[], &experimental, &folklore, &[]);
        assert_eq!(outcome.bonus, 0.0);
        assert!(outcome.applied.is_empty());
    }

    #[test]
    fn doesnt_fire_a_field_scoped_rule_for_a_bed() {
        let PartitionedCompanionRules { scorable, .. } =
            partition_companion_rules(&companions().rules);
        // the rule the case names is in the table, so the case can't pass for want of it
        assert!(scorable
            .iter()
            .any(|rule| rule.id == "desmodium-interception"));
        let history = BTreeMap::new();
        let selected = [need("desmodium")];
        let context = InteractionContext {
            candidate: need("sweet-corn"),
            selected: &selected,
            history_by_year: &history,
            family_of: &no_family,
            koppen_code: "Aw",
            scale: PlantingScale::Bed,
            functional_groups: &companions().functional_groups,
        };
        let outcome = interactions_stage(&context, &scorable, &[], &[], &[]);
        assert!(!outcome
            .applied
            .iter()
            .any(|rule| rule.id == "desmodium-interception"));
    }
}

mod crop_response {
    use super::*;

    #[test]
    fn withholds_a_shade_driven_yield_gain_unless_the_site_is_water_limited() {
        let berries = laub_curve(LaubCropGroup::Berries, None);
        let dryland = laub_relative_yield(&berries, 0.3, true);
        let temperate = laub_relative_yield(&berries, 0.3, false);
        assert!(dryland.interval.upper > 1.0);
        assert!(temperate.interval.upper <= 1.0);
    }

    #[test]
    fn is_never_a_scalar_and_always_attributes_the_band_to_the_crop_term() {
        let band = laub_relative_yield(&laub_curve(LaubCropGroup::CornC4, None), 0.4, false);
        assert_eq!(band.dominant_source, UncertaintySource::CropResponse);
        assert!(band.interval.lower <= band.interval.upper);
        assert!(band.contributions[0]
            .note
            .contains("95 percent confidence interval"));
    }

    #[test]
    fn rejects_the_linear_percent_shade_equals_percent_loss_model() {
        // RSR squared is significant at p = 0.0015, so the linear model is wrong
        for group in [
            LaubCropGroup::LeafyVegetables,
            LaubCropGroup::Berries,
            LaubCropGroup::CornC4,
        ] {
            let central = laub_central_relative_yield(&laub_curve(group, None), 0.4, true);
            assert!((central - (1.0 - 0.4)).abs() > 0.1, "{group:?}");
        }
    }

    #[test]
    fn separates_the_nine_crop_groups_at_the_same_shade_level() {
        let rsr = 0.4;
        let leafy = laub_central_relative_yield(
            &laub_curve(LaubCropGroup::LeafyVegetables, None),
            rsr,
            true,
        );
        let corn = laub_central_relative_yield(&laub_curve(LaubCropGroup::CornC4, None), rsr, true);
        assert!(leafy > corn + 0.3);
    }
}

mod stages_0_to_6_end_to_end {
    use super::*;

    #[test]
    fn explains_every_exclusion_and_produces_a_ranked_set_per_bed() {
        let plot = plot_fixture(vec![
            bed_fixture("bed-a", vec![]),
            bed_fixture("bed-b", vec![]),
        ]);
        let lights = [light("bed-a", 0.25), light("bed-b", 0.55)];
        let sets = run(&site_fixture(), &plot, &lights);

        assert_eq!(sets.len(), 2);
        for set in &sets {
            assert_eq!(set.ranked.len(), catalog().len());
            for recommendation in &set.ranked {
                // the type carries the factor of every exclusion, so its sentence is what's left
                // to check
                if let RecommendationVerdict::Excluded { limiting } = &recommendation.outcome {
                    assert!(
                        limiting.explanation.chars().count() > 10,
                        "{}: {}",
                        recommendation.crop_id,
                        limiting.explanation
                    );
                }
            }
        }
    }

    /// Reading the bed's own plantings as this year's history and running the rotation rule over
    /// them would have a bed holding tomato refuse tomato, pepper and potato as "grown here too
    /// recently". Rotation is what follows a crop and the seasons apply it from their records. What
    /// shares a bed this season is a companion question, answered by the family-clash penalty
    #[test]
    fn never_refuses_a_crop_for_rotation_against_what_shares_the_bed_this_season() {
        let planted = bed_fixture(
            "bed-a",
            vec![json!({
                "id": "bed-a:tomato:100",
                "bedId": "bed-a",
                "cropId": "tomato",
                "cultivarId": null,
                "role": "target-crop",
                "tier": "mid-canopy",
                "sowDay": 100,
                "harvestStartDay": 200,
                "harvestEndDay": 260,
                "plantCount": 4,
            })],
        );
        let plot = plot_fixture(vec![planted]);
        let sets = run(&site_fixture(), &plot, &[light("bed-a", 0.1)]);
        let set = only_set(&sets);
        for id in ["tomato", "pepper-sweet", "potato"] {
            let entry = entry_for(set, id);
            let rotated = matches!(
                &entry.outcome,
                RecommendationVerdict::Excluded { limiting }
                    if matches!(limiting.cause, LimitingFactorKind::Rotation { .. })
            );
            assert!(!rotated, "{id}");
        }
    }

    #[test]
    fn ranks_a_deeply_shaded_bed_lower_than_a_lightly_shaded_one() {
        let plot = plot_fixture(vec![
            bed_fixture("bed-a", vec![]),
            bed_fixture("bed-b", vec![]),
        ]);
        let sets = run(
            &site_fixture(),
            &plot,
            &[light("bed-a", 0.1), light("bed-b", 0.65)],
        );
        let viable = |index: usize| {
            sets[index]
                .ranked
                .iter()
                .filter(|entry| !matches!(entry.outcome, RecommendationVerdict::Excluded { .. }))
                .count()
        };
        assert!(viable(0) > viable(1), "{} against {}", viable(0), viable(1));
    }

    #[test]
    fn is_deterministic_across_runs() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.3)];
        let ids = |sets: Vec<RecommendationSet>| -> Vec<String> {
            sets[0]
                .ranked
                .iter()
                .map(|entry| entry.crop_id.clone())
                .collect()
        };
        assert_eq!(
            ids(run(&site, &plot, &lights)),
            ids(run(&site, &plot, &lights))
        );
    }
}

/// A weighted sum would let a crop through on a climate fit next to nothing. Western wild ginger at
/// Mumbai: the hottest month a fraction inside its envelope, the gate passes on 0.05, and the light
/// and the soil would outvote it to "recommended". The same law that decides the gate decides the
/// verdict, and it names the limb of the envelope that bites
mod a_climate_fit_under_the_marginal_line {
    use super::*;

    #[test]
    fn holds_a_crop_back_on_its_own_whatever_the_light_and_the_soil_add_up_to() {
        // a cold winter, so the cold-winter gate passes, and a July at the edge of the
        // cool-perennial envelope's 30 C ceiling
        let edge = site_with(vec![json!({
            "normals": spread(
                site_json()["normals"].clone(),
                json!({ "monthlyMeanTempC": [-3, -1, 4, 10, 16, 22, 29.5, 28, 22, 14, 7, 0] }),
            ),
        })]);
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&edge, &plot, &[light("bed-a", 0.3)]);
        let ramps = entry_for(only_set(&sets), "ramps");
        let Some(score) = score_in(&ramps.outcome) else {
            panic!(
                "ramps should pass the gates here: {}",
                serde_json::to_string(&ramps.outcome).expect("the outcome writes")
            );
        };
        assert!(score.climate_fit < 0.45, "{}", score.climate_fit);
        assert_eq!(verdict_of(&ramps.outcome), "marginal");
        let RecommendationVerdict::Marginal { limiting, .. } = &ramps.outcome else {
            unreachable!("the verdict was just read as marginal");
        };
        assert_eq!(
            limiting.cause,
            LimitingFactorKind::FaoEcocrop {
                parameter: EcocropParameter::Temperature
            }
        );
    }

    #[test]
    fn orders_equal_scores_by_the_evidence_behind_the_light_threshold_measured_first() {
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&site_fixture(), &plot, &[light("bed-a", 0.1)]);
        let order = |id: &str| match tier_of(&need(id).light.dli_min_mol_m2_day) {
            DataTier::A => 0,
            DataTier::B => 1,
            DataTier::C => 2,
        };
        let mut ties = 0;
        for pair in only_set(&sets).ranked.windows(2) {
            let (above, below) = (&pair[0], &pair[1]);
            let (
                RecommendationVerdict::Recommended { score: high, .. },
                RecommendationVerdict::Recommended { score: low, .. },
            ) = (&above.outcome, &below.outcome)
            else {
                continue;
            };
            if (high.total - low.total).abs() > 1e-9 {
                continue;
            }
            ties += 1;
            assert!(
                order(&above.crop_id) <= order(&below.crop_id),
                "{} above {}",
                above.crop_id,
                below.crop_id
            );
        }
        assert!(ties > 0);
    }
}

// wildlife.test.ts

/// Driven off the shipped catalog and the shipped native ranges, because the thing worth protecting
/// is the answer a grower gets. Phacelia is recorded native to California and the tomato is
/// recorded native to Peru and nowhere else, so with a Californian garden the pair are a real
/// native and a real introduction
const CALIFORNIA: &str = "CAL";

/// No entry in the native ranges answers for this id, standing in for the checklist-miss case
const UNMATCHED: &str = "unmatched-crop";

fn unmatched_crop() -> Crop {
    Crop {
        id: UNMATCHED.to_owned(),
        ..need("tomato").clone()
    }
}

fn preference(
    favor_native: bool,
    favor_pollinators: bool,
    area: Option<&str>,
) -> WildlifePreference {
    WildlifePreference {
        favor_native,
        favor_pollinators,
        botanical_area: area.map(str::to_owned),
    }
}

fn wildlife(crop: &Crop, preference: &WildlifePreference) -> Option<f64> {
    wildlife_match(crop, preference, native_ranges())
}

mod what_the_wildlife_answers_do_to_a_crop {
    use super::*;

    #[test]
    fn says_nothing_at_all_when_neither_question_was_answered_yes() {
        assert_eq!(wildlife(need("borage"), &no_wildlife_preference()), None);
        assert!(!asks_anything(&no_wildlife_preference()));
    }

    #[test]
    fn separates_a_native_from_an_introduction_in_the_same_garden() {
        let native = preference(true, false, Some(CALIFORNIA));
        assert_eq!(wildlife(need("phacelia"), &native), Some(1.0));
        assert_eq!(wildlife(need("tomato"), &native), Some(0.0));
    }

    /// The rule the whole honesty of the native answer rests on. `is_native_in` answers `None` for
    /// a crop the checklist has no accepted name for and for a garden off the region grid, and a
    /// `None` term is dropped from the mean. Scoring it zero would sink a plant nobody has checked
    /// below one that was checked and found introduced, which is the ranking quietly making a claim
    /// Kew hasn't made
    #[test]
    fn drops_an_unanswerable_native_term_so_it_never_scores_against_the_crop() {
        let unknown = unmatched_crop();
        // no region, so there's no native term at all and nothing else was asked
        assert_eq!(wildlife(&unknown, &preference(true, false, None)), None);
        // and a crop the checklist can't name is dropped even where the region is known
        assert_eq!(
            wildlife(&unknown, &preference(true, false, Some(CALIFORNIA))),
            None
        );
    }

    #[test]
    fn scores_an_unnameable_crop_on_the_pollinator_half_alone_at_its_full_weight() {
        let unknown = unmatched_crop();
        // the native term is dropped, so this is the forage score on its own
        let forage_only = wildlife(&unknown, &preference(false, true, Some(CALIFORNIA)));
        assert_eq!(
            wildlife(&unknown, &preference(true, true, Some(CALIFORNIA))),
            forage_only
        );
    }

    #[test]
    fn ranks_what_feeds_pollinators_above_what_is_picked_before_it_flowers() {
        let pollinators = preference(false, true, None);
        let borage = wildlife(need("borage"), &pollinators).unwrap_or(0.0);
        let apple = wildlife(need("apple"), &pollinators).unwrap_or(0.0);
        let lettuce = wildlife(need("lettuce-leaf"), &pollinators).unwrap_or(0.0);
        assert!(borage > apple, "{borage} against {apple}");
        assert!(apple > lettuce, "{apple} against {lettuce}");
        assert_eq!(lettuce, 0.0);
    }

    #[test]
    fn averages_the_two_questions_when_both_were_asked() {
        let both = preference(true, true, Some(CALIFORNIA));
        // native in California and a top forage plant, so both terms are 1
        assert_eq!(wildlife(need("phacelia"), &both), Some(1.0));
        // introduced there, and picked before it flowers, so both terms are 0
        assert_eq!(wildlife(need("lettuce-leaf"), &both), Some(0.0));
    }
}

mod the_shipped_native_ranges {
    use super::*;

    /// The title says more than the case checks: four citrus crops hold an empty list, which the
    /// native term reads as introduced. What the case pins is that blackberry is the one crop with
    /// no answer
    #[test]
    fn records_a_range_for_every_crop_in_the_catalog_and_never_an_empty_one() {
        let unknown: Vec<&str> = catalog()
            .iter()
            .filter(|crop| wildlife(crop, &preference(true, false, Some(CALIFORNIA))).is_none())
            .map(|crop| crop.id.as_str())
            .collect();
        // every catalog binomial matches an accepted name in the checklist but blackberry's. Its
        // cultivars are hybrids of several wild species, so the row goes by the genus and has no
        // single range. Any other crop appearing here is a change somebody has to argue for
        assert_eq!(unknown, ["blackberry"]);
    }
}

// surroundings.test.ts

/// One of the three cards, with no figure typed
fn card(exposure: SiteExposure) -> SurroundingsAnswers {
    SurroundingsAnswers {
        exposure,
        surroundings_shade_percent: None,
    }
}

/// A figure typed over a card, which it stands in for
fn typed(percent: f64, exposure: SiteExposure) -> SurroundingsAnswers {
    SurroundingsAnswers {
        exposure,
        surroundings_shade_percent: Some(percent),
    }
}

fn empty_footprint() -> Polygon2D {
    Polygon2D {
        exterior: Vec::new(),
        holes: Vec::new(),
    }
}

fn house(id: &str) -> Obstruction {
    Obstruction::House {
        id: id.to_owned(),
        label: "House 1".to_owned(),
        footprint: empty_footprint(),
        height_m: 6.0,
    }
}

fn tree(id: &str) -> Obstruction {
    Obstruction::Tree {
        id: id.to_owned(),
        label: "Tree 1".to_owned(),
        footprint: empty_footprint(),
        crown_base_m: 2.0,
        height_m: 7.0,
        evergreen: false,
        transmittance: 0.033,
        leafless_transmittance: 0.46,
    }
}

const OPEN: SiteExposure = SiteExposure::Open;
const PARTLY_SHELTERED: SiteExposure = SiteExposure::PartlySheltered;
const OVERSHADOWED: SiteExposure = SiteExposure::Overshadowed;

mod what_already_surrounds_a_space {
    use super::*;

    #[test]
    fn leaves_an_open_sky_bed_exactly_as_the_bake_read_it() {
        let bed = light("bed-1", 0.2);
        assert_eq!(shaded_by_surroundings(&bed, surroundings_shade(OPEN)), bed);
    }

    #[test]
    fn dims_the_under_array_light_and_leaves_the_open_sky_reference_alone_so_the_shade_compounds() {
        let bed = light("bed-1", 0.2);
        let shaded = shaded_by_surroundings(&bed, surroundings_shade(PARTLY_SHELTERED));
        let keep = 1.0 - surroundings_shade(PARTLY_SHELTERED);
        for month in 0..12 {
            assert!(close_to(
                shaded.monthly_mean_dli_mol_m2_day[month],
                bed.monthly_mean_dli_mol_m2_day[month] * keep,
                6
            ));
            assert!(close_to(
                shaded.monthly_min_dli_mol_m2_day[month],
                bed.monthly_min_dli_mol_m2_day[month] * keep,
                6
            ));
            assert_eq!(
                shaded.monthly_open_sky_dli_mol_m2_day[month],
                bed.monthly_open_sky_dli_mol_m2_day[month]
            );
            // a fifth taken by the panels and three tenths by the surroundings is 1 - 0.8 x 0.7
            assert!(close_to(
                shaded.monthly_rsr[month],
                1.0 - (1.0 - bed.monthly_rsr[month]) * keep,
                6
            ));
        }
        assert!(close_to(
            shaded.annual_mean_dli_mol_m2_day,
            bed.annual_mean_dli_mol_m2_day * keep,
            6
        ));
        assert_eq!(shaded.sky_view_factor, bed.sky_view_factor);
    }

    #[test]
    fn scales_the_mean_by_0_7_for_a_space_shaded_part_of_the_day_and_leaves_the_baked_mean_as_the_bake_read_it(
    ) {
        let bed = light("bed-1", 0.2);
        let shaded = shaded_by_surroundings(&bed, surroundings_shade(PARTLY_SHELTERED));
        for month in 0..12 {
            assert!(close_to(
                shaded.monthly_mean_dli_mol_m2_day[month],
                bed.monthly_mean_dli_mol_m2_day[month] * 0.7,
                6
            ));
        }
        assert_eq!(
            shaded.monthly_baked_mean_dli_mol_m2_day,
            bed.monthly_mean_dli_mol_m2_day
        );
    }

    #[test]
    fn takes_more_off_a_space_in_shade_most_of_the_day_than_one_shaded_part_of_it() {
        let bed = light("bed-1", 0.0);
        let part = shaded_by_surroundings(&bed, surroundings_shade(PARTLY_SHELTERED));
        let most = shaded_by_surroundings(&bed, surroundings_shade(OVERSHADOWED));
        assert!(most.annual_mean_dli_mol_m2_day < part.annual_mean_dli_mol_m2_day);
        assert!(surroundings_shade(OVERSHADOWED) > surroundings_shade(PARTLY_SHELTERED));
    }

    #[test]
    fn says_what_it_did_on_the_light_step_and_nothing_for_open_sky() {
        assert_eq!(surroundings_note(&card(OPEN), &[]), None);
        let part = surroundings_note(&card(PARTLY_SHELTERED), &[]).expect("a note");
        assert!(part.contains("30%"), "{part}");
        let most = surroundings_note(&card(OVERSHADOWED), &[]).expect("a note");
        assert!(most.contains("60%"), "{most}");
        assert!(matches!(surroundings_claim(), Cited::Unsourced { .. }));
    }

    #[test]
    fn says_what_a_typed_figure_took_off_in_the_percent_as_typed_and_nothing_for_a_figure_of_0() {
        assert_eq!(
            surroundings_note(&typed(45.0, OVERSHADOWED), &[]).as_deref(),
            Some("Your figure of 45% shade takes 45% off every figure here before the panels do. The map on the ground shows the panels' shade alone.")
        );
        let rounded = surroundings_note(&typed(42.6, OPEN), &[]).expect("a note");
        assert!(
            rounded.contains("Your figure of 43% shade takes 43% off"),
            "{rounded}"
        );
        assert_eq!(surroundings_note(&typed(0.0, OVERSHADOWED), &[]), None);
    }

    #[test]
    fn says_what_was_drawn_took_the_place_of_the_answer_whatever_the_answer_was() {
        let drawn = [house("house-1")];
        assert_eq!(
            surroundings_note(&card(OPEN), &drawn).as_deref(),
            Some("A house you drew shades every figure here and the map on the ground. Your answer to what is around the space isn't applied while a house or a tree is drawn.")
        );
        assert_eq!(
            surroundings_note(&card(OVERSHADOWED), &drawn),
            surroundings_note(&card(OPEN), &drawn)
        );
        assert_eq!(
            surroundings_note(&typed(45.0, OPEN), &drawn),
            surroundings_note(&card(OPEN), &drawn)
        );
    }

    #[test]
    fn names_houses_in_the_plural_once_more_than_one_is_drawn() {
        assert_eq!(
            surroundings_note(&card(OPEN), &[house("house-1"), house("house-2")]).as_deref(),
            Some("2 houses you drew shade every figure here and the map on the ground. Your answer to what is around the space isn't applied while a house or a tree is drawn.")
        );
    }

    #[test]
    fn names_a_tree_the_same_way_and_a_house_and_a_tree_together() {
        assert_eq!(
            surroundings_note(&card(OPEN), &[tree("tree-1")]).as_deref(),
            Some("A tree you drew shades every figure here and the map on the ground. Your answer to what is around the space isn't applied while a house or a tree is drawn.")
        );
        assert_eq!(
            surroundings_note(&card(OPEN), &[house("house-1"), tree("tree-1")]).as_deref(),
            Some("A house and a tree you drew shade every figure here and the map on the ground. Your answer to what is around the space isn't applied while a house or a tree is drawn.")
        );
    }
}

mod drawn_phrase {
    use super::*;

    #[test]
    fn counts_each_kind_and_joins_two_kinds_with_and() {
        assert_eq!(drawn_phrase(&[house("house-1")]), "a house");
        assert_eq!(drawn_phrase(&[tree("tree-1")]), "a tree");
        assert_eq!(
            drawn_phrase(&[house("house-1"), tree("tree-1")]),
            "a house and a tree"
        );
        assert_eq!(
            drawn_phrase(&[house("house-1"), house("house-2")]),
            "2 houses"
        );
        assert_eq!(
            drawn_phrase(&[house("house-1"), house("house-2"), tree("tree-1")]),
            "2 houses and a tree"
        );
    }

    #[test]
    fn is_empty_with_nothing_drawn() {
        assert_eq!(drawn_phrase(&[]), "");
    }
}

mod the_share_the_surroundings_answer_takes {
    use super::*;

    #[test]
    fn is_the_cards_share_while_no_figure_is_typed() {
        assert_eq!(surroundings_share(&card(OPEN)), surroundings_shade(OPEN));
        assert_eq!(
            surroundings_share(&card(PARTLY_SHELTERED)),
            surroundings_shade(PARTLY_SHELTERED)
        );
        assert_eq!(
            surroundings_share(&card(OVERSHADOWED)),
            surroundings_shade(OVERSHADOWED)
        );
    }

    #[test]
    fn is_the_typed_figure_over_100_once_one_is_typed_whatever_the_card_says() {
        assert!(close_to(
            surroundings_share(&typed(45.0, OVERSHADOWED)),
            0.45,
            12
        ));
        assert_eq!(surroundings_share(&typed(0.0, OVERSHADOWED)), 0.0);
        assert_eq!(surroundings_share(&typed(100.0, OPEN)), 1.0);
    }

    #[test]
    fn holds_a_figure_outside_0_to_100_to_the_range() {
        assert_eq!(surroundings_share(&typed(150.0, OPEN)), 1.0);
        assert_eq!(surroundings_share(&typed(-5.0, OVERSHADOWED)), 0.0);
    }
}

mod which_answer_the_surroundings_share_reads {
    use super::*;

    #[test]
    fn is_the_answer_given_with_nothing_drawn_card_or_figure() {
        assert_eq!(
            surroundings_in_force(&[], &card(OVERSHADOWED)),
            surroundings_shade(OVERSHADOWED)
        );
        assert_eq!(surroundings_in_force(&[], &card(OPEN)), 0.0);
        assert!(close_to(
            surroundings_in_force(&[], &typed(45.0, PARTLY_SHELTERED)),
            0.45,
            12
        ));
    }

    #[test]
    fn is_nothing_the_moment_a_house_stands_whatever_was_answered_or_typed() {
        assert_eq!(
            surroundings_in_force(&[house("house-1")], &card(OVERSHADOWED)),
            0.0
        );
        assert_eq!(
            surroundings_in_force(&[house("house-1"), house("house-2")], &typed(45.0, OPEN)),
            0.0
        );
    }

    #[test]
    fn is_nothing_the_moment_a_tree_stands_too() {
        assert_eq!(
            surroundings_in_force(&[tree("tree-1")], &card(OVERSHADOWED)),
            0.0
        );
        assert_eq!(
            surroundings_in_force(&[tree("tree-1")], &typed(80.0, PARTLY_SHELTERED)),
            0.0
        );
    }

    /// The layout search is handed these answers, so they have to say what the share above says.
    /// The TypeScript case carries an `ambition` field through, and the Rust answers hold the two
    /// surroundings answers alone, so there's no third field to carry
    #[test]
    fn gives_the_search_open_sky_and_no_figure_while_anything_is_drawn_and_the_answers_otherwise() {
        let given = typed(45.0, OVERSHADOWED);
        assert_eq!(answers_in_force(&[], &given), given);
        assert_eq!(
            answers_in_force(&[house("house-1")], &given),
            SurroundingsAnswers {
                exposure: OPEN,
                surroundings_shade_percent: None,
            }
        );
        assert_eq!(
            answers_in_force(&[tree("tree-1")], &card(PARTLY_SHELTERED)),
            card(OPEN)
        );
    }
}

// calendar.test.ts, the two determinism cases that reach auto.ts

mod determinism {
    use super::*;

    #[test]
    fn produces_an_identical_plan_across_runs_and_ranks_the_shade_tolerant_crop_first() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.3)];
        let input = auto_input(&site, &plot, &lights);
        let first = auto_recommend(&input);
        let second = auto_recommend(&input);
        assert_eq!(
            serde_json::to_string(&first).expect("the plan writes"),
            serde_json::to_string(&second).expect("the plan writes")
        );

        let bed = &first.beds[0];
        let plans = &bed.ranked;
        assert_eq!(plans.len(), catalog().len());
        assert_eq!(bed.calendar.entries.len(), catalog().len());
        let recommended: Vec<&CropPlan> = plans
            .iter()
            .filter(|plan| {
                matches!(
                    plan.recommendation.outcome,
                    RecommendationVerdict::Recommended { .. }
                )
            })
            .collect();
        assert!(!recommended.is_empty());
        // a recommendation the calendar can't deliver never outranks one it can
        let scores: Vec<f64> = recommended.iter().map(|plan| plan.score).collect();
        let mut descending = scores.clone();
        descending.sort_by(|a, b| b.total_cmp(a));
        assert_eq!(scores, descending);
        for plan in &recommended {
            assert_ne!(
                kind(&plan.calendar.feasibility),
                "light-limited",
                "{}",
                plan.recommendation.crop_id
            );
        }
        for plan in plans {
            if !matches!(
                plan.recommendation.outcome,
                RecommendationVerdict::Recommended { .. }
            ) {
                assert!(plan.limiting.is_some(), "{}", plan.recommendation.crop_id);
            }
        }
    }

    #[test]
    fn discards_the_pipeline_score_of_a_crop_whose_calendar_cant_deliver() {
        assert_eq!(
            calendar_confidence(&CalendarFeasibility::SeasonTooShort {
                shortfall_days: 10.0,
                reason: SeasonShortfall::Frost,
            }),
            0.0
        );
        assert_eq!(
            calendar_confidence(&CalendarFeasibility::LightLimited { month: 5 }),
            0.0
        );
        assert_eq!(
            calendar_confidence(&CalendarFeasibility::Fits { slack_days: 60.0 }),
            1.0
        );
        assert!(calendar_confidence(&CalendarFeasibility::Fits { slack_days: 0.0 }) < 1.0);
    }
}

// plan_bed over the example plot

/// `tests/fixtures/plot.json`, the example garden's four beds under one array, with what's planted
/// in each
fn example_plot() -> GardenPlot {
    serde_json::from_str(PLOT).expect("plot.json reads as a GardenPlot")
}

mod plan_bed_over_the_example_plot {
    use super::*;

    /// Each bed under the baked light of `bed-light.json`, which is what a bed of the example
    /// garden reads once the bake has run
    #[test]
    fn lists_every_crop_once_per_bed_in_verdict_order() {
        let site = site_fixture();
        let plot = example_plot();
        let input = auto_input(&site, &plot, &[]);
        let mut catalog_ids: Vec<&str> = catalog().iter().map(|crop| crop.id.as_str()).collect();
        catalog_ids.sort_unstable();
        for bed in &plot.beds {
            let plan = plan_bed(&input, &baked_light(&bed.id));
            assert_eq!(plan.bed_id, bed.id);
            assert_eq!(plan.calendar.bed_id, bed.id);
            assert_eq!(plan.calendar.entries.len(), catalog().len());
            let mut ids: Vec<&str> = plan
                .ranked
                .iter()
                .map(|crop_plan| crop_plan.recommendation.crop_id.as_str())
                .collect();
            ids.sort_unstable();
            assert_eq!(ids, catalog_ids, "{}: every crop once", bed.id);
            for pair in plan.ranked.windows(2) {
                let (above, below) = (&pair[0], &pair[1]);
                let (high, low) = (
                    verdict_order(&above.recommendation.outcome),
                    verdict_order(&below.recommendation.outcome),
                );
                assert!(high <= low, "{}: verdict order", bed.id);
                if high == low {
                    assert!(above.score >= below.score - 1e-9, "{}: score order", bed.id);
                }
            }
            for crop_plan in &plan.ranked {
                assert_eq!(crop_plan.recommendation.bed_id, bed.id);
                assert_eq!(crop_plan.calendar.crop_id, crop_plan.recommendation.crop_id);
            }
        }
    }

    /// The first bed holds tomato, lablab and napa cabbage. Under the baked light three crops
    /// pass, and the excluded ones, all at -1, follow in id order. The TypeScript's `planBed` over
    /// the same input lists the same ten
    #[test]
    fn ranks_the_first_beds_top_ten() {
        let site = site_fixture();
        let plot = example_plot();
        let input = auto_input(&site, &plot, &[]);
        let plan = plan_bed(&input, &baked_light(&plot.beds[0].id));
        let top: Vec<(&str, &str)> = plan
            .ranked
            .iter()
            .take(10)
            .map(|crop_plan| {
                (
                    crop_plan.recommendation.crop_id.as_str(),
                    verdict_of(&crop_plan.recommendation.outcome),
                )
            })
            .collect();
        assert_eq!(
            top,
            [
                ("wild-ginger", "recommended"),
                ("ramps", "recommended"),
                ("teaberry", "recommended"),
                ("adzuki-bean", "excluded"),
                ("alfalfa", "excluded"),
                ("almond", "excluded"),
                ("amaranth-grain", "excluded"),
                ("american-persimmon", "excluded"),
                ("anise-hyssop", "excluded"),
                ("apple", "excluded"),
            ]
        );
    }

    #[test]
    fn plans_every_bed_the_light_names_at_the_default_frost_level() {
        let site = site_fixture();
        let plot = example_plot();
        let lights: Vec<BedLight> = plot.beds.iter().map(|bed| baked_light(&bed.id)).collect();
        let input = auto_input(&site, &plot, &lights);
        let garden = auto_recommend(&input);
        assert_eq!(garden.frost_percentile, P20);
        assert_eq!(garden.beds.len(), lights.len());
        for (bed, light) in garden.beds.iter().zip(&lights) {
            assert_eq!(*bed, plan_bed(&input, light));
        }
    }
}

// What no TypeScript case checks: the ranking

/// The top-level keys of a JSON object in the order they were written
struct KeysInOrder(Vec<String>);

impl<'de> Deserialize<'de> for KeysInOrder {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keys;
        impl<'de> serde::de::Visitor<'de> for Keys {
            type Value = KeysInOrder;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<KeysInOrder, A::Error> {
                let mut keys = Vec::new();
                while let Some((key, _)) = map.next_entry::<String, serde::de::IgnoredAny>()? {
                    keys.push(key);
                }
                Ok(KeysInOrder(keys))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

fn keys_of<T: Serialize>(value: &T) -> Vec<String> {
    let text = serde_json::to_string(value).expect("the value writes as JSON");
    serde_json::from_str::<KeysInOrder>(&text)
        .expect("the value writes as an object")
        .0
}

/// A candidate built by hand, for the ranking alone: only the verdict, the total and the id matter
/// to `rank`
fn candidate(crop_id: &str, verdict: &str, total: f64) -> CropRecommendation {
    let breakdown = ScoreBreakdown {
        light_fit: 0.0,
        shade_benefit_bonus: 0.0,
        climate_fit: 0.0,
        soil_fit: 0.0,
        interaction_bonus: 0.0,
        competition_penalty: 0.0,
        user_preference_match: 0.0,
        total,
    };
    let estimate = estimate_yield(
        crop_id,
        "bed-a",
        &laub_curve(LaubCropGroup::LeafyVegetables, None),
        0.3,
        0.0,
        false,
        &[],
        None,
    );
    let limiting = LimitingFactor {
        stage: PipelineStage::Rank,
        cause: LimitingFactorKind::LowCombinedScore,
        membership: total,
        explanation: "held back by hand".to_owned(),
    };
    let outcome = match verdict {
        "recommended" => RecommendationVerdict::Recommended {
            score: breakdown,
            estimate,
        },
        "marginal" => RecommendationVerdict::Marginal {
            score: breakdown,
            estimate,
            limiting,
        },
        _ => RecommendationVerdict::Excluded { limiting },
    };
    CropRecommendation {
        crop_id: crop_id.to_owned(),
        cultivar_id: None,
        bed_id: "bed-a".to_owned(),
        light: shaded(),
        supporting_rules: Vec::new(),
        requires_management: Vec::new(),
        outcome,
    }
}

fn ranked_ids(set: &RecommendationSet) -> Vec<&str> {
    set.ranked
        .iter()
        .map(|entry| entry.crop_id.as_str())
        .collect()
}

mod the_ranking {
    use super::*;

    #[test]
    fn weighs_six_terms_that_sum_to_one_and_says_the_choice_is_this_apps() {
        let weights = default_weights();
        let sum = weights.light
            + weights.climate
            + weights.soil
            + weights.interaction
            + weights.competition
            + weights.user_preference;
        assert!((sum - 1.0).abs() < 1e-12, "{sum}");
        assert_eq!(
            serde_json::to_value(weights_claim()).expect("the claim writes"),
            json!({
                "provenance": "unsourced",
                "value": {
                    "light": 0.35,
                    "climate": 0.25,
                    "soil": 0.15,
                    "interaction": 0.1,
                    "competition": 0.1,
                    "userPreference": 0.05,
                },
                "tier": null,
                "citations": [],
                "justification": "The ranking weights (light 0.35, climate 0.25, soil 0.15, companion interaction 0.1, crowding 0.1, preference 0.05) are a design choice of this app. No cited study sets how much each of these terms should count for a garden bed",
                "caveat": null,
            })
        );
    }

    #[test]
    fn sums_the_weighted_terms_left_to_right_and_takes_the_competition_penalty_off() {
        let weights = default_weights();
        let breakdown = score(0.8, 0.1, 0.7, 0.9, 0.2, 0.3, 1.0, &weights);
        let expected: f64 =
            0.35 * (0.8 + 0.1) + 0.25 * 0.7 + 0.15 * 0.9 + 0.1 * 0.2 - 0.1 * 0.3 + 0.05 * 1.0;
        assert_eq!(breakdown.total.to_bits(), expected.to_bits());
        assert_eq!(
            (
                breakdown.light_fit,
                breakdown.shade_benefit_bonus,
                breakdown.climate_fit,
                breakdown.soil_fit,
                breakdown.interaction_bonus,
                breakdown.competition_penalty,
                breakdown.user_preference_match,
            ),
            (0.8, 0.1, 0.7, 0.9, 0.2, 0.3, 1.0)
        );
        assert_eq!(
            keys_of(&breakdown),
            [
                "lightFit",
                "shadeBenefitBonus",
                "climateFit",
                "soilFit",
                "interactionBonus",
                "competitionPenalty",
                "userPreferenceMatch",
                "total",
            ]
        );
    }

    #[test]
    fn reads_an_excluded_crop_at_minus_one_and_lists_the_verdicts_in_order() {
        let recommended = candidate("kale", "recommended", 0.6);
        let marginal = candidate("kale", "marginal", 0.3);
        let excluded = candidate("kale", "excluded", 0.9);
        assert_eq!(score_of(&recommended), 0.6);
        assert_eq!(score_of(&marginal), 0.3);
        assert_eq!(score_of(&excluded), -1.0);
        assert_eq!(
            [
                verdict_order(&recommended.outcome),
                verdict_order(&marginal.outcome),
                verdict_order(&excluded.outcome),
            ],
            [0, 1, 2]
        );
    }

    /// Four scores within 9e-10 of each other tie, so the measured thresholds lead them and the id
    /// orders each tier. A fifth 1.6e-9 below the lowest of them is past the tolerance, and its
    /// Tier A threshold doesn't lift it
    #[test]
    fn breaks_ties_on_the_verdict_then_the_score_then_the_evidence_then_the_id() {
        let candidates = vec![
            candidate("excluded-crop", "excluded", 0.0),
            candidate("marginal-crop", "marginal", 0.9),
            candidate("just-below", "recommended", 0.5 - 2e-9),
            candidate("tied-c", "recommended", 0.5 + 5e-10),
            candidate("tied-b", "recommended", 0.5),
            candidate("tied-a-zeta", "recommended", 0.5),
            candidate("tied-a-alpha", "recommended", 0.5 - 4e-10),
            candidate("top", "recommended", 0.7),
        ];
        let tier_of = |id: &str| match id {
            "tied-a-alpha" | "tied-a-zeta" | "just-below" => DataTier::A,
            "tied-b" => DataTier::B,
            _ => DataTier::C,
        };
        let set = rank(candidates, tier_of);
        assert_eq!(
            ranked_ids(&set),
            [
                "top",
                "tied-a-alpha",
                "tied-a-zeta",
                "tied-b",
                "tied-c",
                "just-below",
                "marginal-crop",
                "excluded-crop",
            ]
        );
        assert_eq!(set.bed_id, "bed-a");
        assert_eq!(set.generated_at_stage, PipelineStage::Rank);
    }

    /// `localeCompare` orders a hyphen before a digit and a digit before a letter, as their bytes
    /// do, and so does the port's byte comparison. Bun's `localeCompare` sorts these four the same
    #[test]
    fn orders_equal_crops_by_their_ids_byte_for_byte() {
        let candidates = ["peppermint", "pepper2", "pepper-hot", "pepper"]
            .map(|id| candidate(id, "recommended", 0.5))
            .to_vec();
        let set = rank(candidates, |_| DataTier::C);
        assert_eq!(
            ranked_ids(&set),
            ["pepper", "pepper-hot", "pepper2", "peppermint"]
        );
    }

    /// The byte comparison stands for `localeCompare` because no two catalog ids differ in case or
    /// carry anything past lowercase ASCII letters, digits and hyphens
    #[test]
    fn holds_catalog_ids_a_byte_comparison_orders_as_locale_compare_does() {
        let mut seen = std::collections::BTreeSet::new();
        for crop in catalog() {
            assert!(
                crop.id
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
                "{}",
                crop.id
            );
            assert!(seen.insert(crop.id.to_ascii_lowercase()), "{}", crop.id);
        }
    }

    #[test]
    fn names_no_bed_for_an_empty_list() {
        let set = rank(Vec::new(), |_| DataTier::C);
        assert_eq!(set.bed_id, "");
        assert!(set.ranked.is_empty());
    }
}

// What no TypeScript case checks: the pipeline

mod the_pipeline {
    use super::*;

    #[test]
    fn writes_a_recommendation_with_the_typescripts_keys_in_build_order() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&site, &plot, &[light("bed-a", 0.3)]);
        let set = only_set(&sets);
        assert_eq!(keys_of(set), ["bedId", "ranked", "generatedAtStage"]);
        assert_eq!(
            serde_json::to_value(set.generated_at_stage).expect("the stage writes"),
            json!("rank")
        );
        let recommendation_keys = [
            "cropId",
            "cultivarId",
            "bedId",
            "light",
            "supportingRules",
            "requiresManagement",
            "outcome",
        ];
        let excluded = set
            .ranked
            .iter()
            .find(|entry| verdict_of(&entry.outcome) == "excluded")
            .expect("an excluded crop");
        assert_eq!(keys_of(excluded), recommendation_keys);
        assert_eq!(keys_of(&excluded.outcome), ["verdict", "limiting"]);
        assert_eq!(excluded.cultivar_id, None);
        let recommended = set
            .ranked
            .iter()
            .find(|entry| verdict_of(&entry.outcome) == "recommended")
            .expect("a recommended crop");
        assert_eq!(keys_of(recommended), recommendation_keys);
        assert_eq!(
            keys_of(&recommended.outcome),
            ["verdict", "score", "estimate"]
        );
        let marginal = set
            .ranked
            .iter()
            .find(|entry| verdict_of(&entry.outcome) == "marginal")
            .expect("a marginal crop");
        assert_eq!(
            keys_of(&marginal.outcome),
            ["verdict", "score", "estimate", "limiting"]
        );
        // and a written recommendation reads back as itself
        let text = serde_json::to_string(recommended).expect("the recommendation writes");
        let read: CropRecommendation = serde_json::from_str(&text).expect("it reads back");
        assert_eq!(&read, recommended);
    }

    /// The kilogram band reads the full-sun yield off the catalog record the pipeline ranks, so the
    /// one crop given a full-sun yield here gets the band scaled by it and every other crop none
    #[test]
    fn scales_a_crop_by_the_full_sun_yield_on_its_own_record() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.1)];
        let estimated = |entry: &CropRecommendation| match &entry.outcome {
            RecommendationVerdict::Recommended { estimate, .. }
            | RecommendationVerdict::Marginal { estimate, .. } => Some(estimate.clone()),
            RecommendationVerdict::Excluded { .. } => None,
        };
        let baseline = run(&site, &plot, &lights);
        let chosen = only_set(&baseline)
            .ranked
            .iter()
            .find(|entry| estimated(entry).is_some())
            .map(|entry| entry.crop_id.clone())
            .expect("a crop the bed passes");
        let full_sun = cited_derived(
            interval(3.0, 6.0),
            DataTier::B,
            &["fixture-guide"],
            "A fixture's full-sun yield",
            None,
        );
        let crops: Vec<Crop> = catalog()
            .iter()
            .map(|crop| Crop {
                full_sun_yield: (crop.id == chosen).then(|| FullSunYield {
                    record: full_sun.clone(),
                    basis: None,
                }),
                ..crop.clone()
            })
            .collect();
        let sets = run_recommendation_pipeline(&PipelineInput {
            catalog: &crops,
            ..pipeline_input(&site, &plot, &lights)
        });
        let mut scaled = 0;
        for entry in &only_set(&sets).ranked {
            let Some(estimate) = estimated(entry) else {
                continue;
            };
            let Some(absolute) = &estimate.absolute_yield_kg_per_m2_season else {
                assert_ne!(entry.crop_id, chosen);
                continue;
            };
            scaled += 1;
            assert_eq!(entry.crop_id, chosen);
            let relative = estimate.relative_yield.interval;
            assert_eq!(absolute.interval.lower, relative.lower * 3.0);
            assert_eq!(absolute.interval.upper, relative.upper * 6.0);
        }
        assert_eq!(scaled, 1);
    }

    #[test]
    fn carries_the_tier_c_caveat_on_an_inferred_light_threshold_alone() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&site, &plot, &[light("bed-a", 0.1)]);
        let mut inferred = 0;
        let mut measured = 0;
        for entry in &only_set(&sets).ranked {
            let (RecommendationVerdict::Recommended { estimate, .. }
            | RecommendationVerdict::Marginal { estimate, .. }) = &entry.outcome
            else {
                continue;
            };
            let caveats: Vec<&str> = estimate
                .caveats
                .iter()
                .filter(|caveat| caveat.code == YieldCaveatCode::TierCInference)
                .map(|caveat| caveat.message.as_str())
                .collect();
            if tier_of(&need(&entry.crop_id).light.dli_min_mol_m2_day) == DataTier::C {
                inferred += 1;
                assert_eq!(
                    caveats,
                    ["The DLI threshold for this crop is inferred from its sun-hour class. Treat the number itself as provisional"],
                    "{}",
                    entry.crop_id
                );
                assert_eq!(estimate.caveats[0].code, YieldCaveatCode::TierCInference);
            } else {
                measured += 1;
                assert!(caveats.is_empty(), "{}", entry.crop_id);
            }
        }
        assert!(inferred > 0 && measured > 0, "{inferred} and {measured}");
    }

    /// No catalog crop reaches this branch at the fixture sites, so the weights are scaled to a
    /// tenth: a crop nothing holds back then falls under the marginal line on its total alone
    #[test]
    fn marks_a_crop_nothing_excludes_down_on_a_low_combined_score() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.3)];
        let full = default_weights();
        let tenth = ScoreWeights {
            light: full.light / 10.0,
            climate: full.climate / 10.0,
            soil: full.soil / 10.0,
            interaction: full.interaction / 10.0,
            competition: full.competition / 10.0,
            user_preference: full.user_preference / 10.0,
        };
        let sets = run_recommendation_pipeline(&PipelineInput {
            weights: tenth,
            ..pipeline_input(&site, &plot, &lights)
        });
        let set = only_set(&sets);
        assert!(!set
            .ranked
            .iter()
            .any(|entry| verdict_of(&entry.outcome) == "recommended"));
        let mut low = 0;
        for entry in &set.ranked {
            let RecommendationVerdict::Marginal {
                score, limiting, ..
            } = &entry.outcome
            else {
                continue;
            };
            if limiting.cause != LimitingFactorKind::LowCombinedScore {
                continue;
            }
            low += 1;
            assert_eq!(limiting.stage, PipelineStage::Rank);
            assert_eq!(limiting.membership, score.total);
            assert_eq!(
                limiting.explanation,
                "Nothing excludes this crop, but its combined fit is low enough that better options exist for this bed"
            );
        }
        assert!(low > 0);
    }

    #[test]
    fn names_the_limb_of_the_envelope_that_holds_a_crop_back() {
        let edge = site_with(vec![json!({
            "normals": spread(
                site_json()["normals"].clone(),
                json!({ "monthlyMeanTempC": [-3, -1, 4, 10, 16, 22, 29.5, 28, 22, 14, 7, 0] }),
            ),
        })]);
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&edge, &plot, &[light("bed-a", 0.3)]);
        let ramps = entry_for(only_set(&sets), "ramps");
        let RecommendationVerdict::Marginal {
            score, limiting, ..
        } = &ramps.outcome
        else {
            panic!("ramps reads {}", verdict_of(&ramps.outcome));
        };
        assert_eq!(limiting.stage, PipelineStage::ClimateGate);
        assert_eq!(limiting.membership, score.climate_fit);
        assert_eq!(
            limiting.explanation,
            "The site sits at the edge of this crop's ECOCROP temperature envelope"
        );
        assert!(score.climate_fit < MARGINAL_SCORE);
    }

    #[test]
    fn lifts_a_named_crop_by_the_preference_weight_and_never_past_it() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.1)];
        let plain = run(&site, &plot, &lights);
        let preferred = ["tomato".to_owned()];
        let named = run_recommendation_pipeline(&PipelineInput {
            preferred_crop_ids: &preferred,
            ..pipeline_input(&site, &plot, &lights)
        });
        let total_of = |sets: &[RecommendationSet], id: &str| {
            let entry = entry_for(only_set(sets), id);
            *score_in(&entry.outcome).unwrap_or_else(|| panic!("{id} passes the gates"))
        };
        let before = total_of(&plain, "tomato");
        let after = total_of(&named, "tomato");
        assert_eq!(before.user_preference_match, 0.0);
        assert_eq!(after.user_preference_match, 1.0);
        assert_eq!(after.total, before.total + 0.05);
        assert_eq!(total_of(&named, "kale"), total_of(&plain, "kale"));

        // asking for natives as well shares the one weight: an introduced crop named outright
        // keeps 1, a native nobody named gets 1 too, and a native named outright gets 1 and no
        // more
        let both = ["tomato".to_owned(), "phacelia".to_owned()];
        let natives = run_recommendation_pipeline(&PipelineInput {
            preferred_crop_ids: &both,
            wildlife: Some(preference(true, false, Some(CALIFORNIA))),
            ..pipeline_input(&site, &plot, &lights)
        });
        assert_eq!(
            is_native_in("tomato", Some(CALIFORNIA), native_ranges()),
            Some(false)
        );
        assert_eq!(
            is_native_in("phacelia", Some(CALIFORNIA), native_ranges()),
            Some(true)
        );
        assert_eq!(total_of(&natives, "tomato").user_preference_match, 1.0);
        assert_eq!(total_of(&natives, "phacelia").user_preference_match, 1.0);
        let native = only_set(&natives)
            .ranked
            .iter()
            .find(|entry| {
                !both.contains(&entry.crop_id)
                    && score_in(&entry.outcome)
                        .is_some_and(|score| score.user_preference_match == 1.0)
            })
            .expect("a passing crop native to California that nobody named");
        assert_eq!(
            is_native_in(&native.crop_id, Some(CALIFORNIA), native_ranges()),
            Some(true)
        );
    }

    /// One crop the stage refuses for each refusing stage, read against the stage's own outcome.
    /// Avocado fails the climate gate and the light gate both, and the climate's reason is the one
    /// given, since a crop leaves at the first stage that refuses it. Soybean passes the climate
    /// gate, so the light's reason is its own
    #[test]
    fn excludes_each_crop_at_the_first_stage_that_refuses_it() {
        let site = site_fixture();
        let bed = bed_fixture("bed-a", vec![]);
        let plot = plot_fixture(vec![bed.clone()]);
        let bed_light = light("bed-a", 0.1);
        let sets = run(&site, &plot, std::slice::from_ref(&bed_light));
        let set = only_set(&sets);
        let refusal = |id: &str| match &entry_for(set, id).outcome {
            RecommendationVerdict::Excluded { limiting } => limiting.clone(),
            other => panic!("{id} reads {}", verdict_of(other)),
        };
        assert!(!light_gate(need("avocado"), &bed_light, &site, P20).passed);
        for id in ["avocado", "winged-bean", "adzuki-bean"] {
            let limiting = refusal(id);
            assert_eq!(limiting.stage, PipelineStage::ClimateGate, "{id}");
            assert_eq!(
                Some(limiting),
                climate_gate(need(id), &site, P20).limiting,
                "{id}"
            );
        }
        for id in ["apple", "asparagus", "soybean"] {
            let limiting = refusal(id);
            assert_eq!(limiting.stage, PipelineStage::LightGate, "{id}");
            assert_eq!(
                Some(limiting),
                light_gate(need(id), &bed_light, &site, P20).limiting,
                "{id}"
            );
        }
        let blueberry = refusal("blueberry");
        assert_eq!(blueberry.stage, PipelineStage::SoilWater);
        assert_eq!(
            Some(blueberry),
            soil_water_stage(need("blueberry"), &bed, &site).limiting
        );
        let walnut = refusal("black-walnut");
        assert_eq!(walnut.stage, PipelineStage::SpaceStructure);
        assert_eq!(
            Some(walnut),
            space_stage(need("black-walnut"), &bed, &[], DEFAULT_TARGET_YEAR).limiting
        );
    }

    /// A dry site and a bed nobody waters, with 0.4 m of soil raised 0.3 m
    fn dry_garden() -> (Site, Bed) {
        let dry = site_with(vec![json!({
            "waterLimitation": water_limited(0.9),
            "heatDaysAbove30C": 120,
        })]);
        let mut bed = bed_fixture("bed-a", vec![]);
        bed.irrigation.method = IrrigationMethod::None;
        bed.irrigation.available = false;
        bed.irrigation.applied_mm_per_year = 0.0;
        bed.soil.effective_depth_m = 0.4;
        (dry, bed)
    }

    /// Lettuce in a bed reading 30 mol/m²/d every month, whole months over its tipburn figure of 17
    fn lettuce_at_thirty(site: &Site) -> CropRecommendation {
        let thirty = BedLight {
            monthly_mean_dli_mol_m2_day: [30.0; 12],
            monthly_baked_mean_dli_mol_m2_day: [30.0; 12],
            monthly_min_dli_mol_m2_day: [27.0; 12],
            monthly_open_sky_dli_mol_m2_day: [30.0; 12],
            ..light("bed-a", 0.0)
        };
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(site, &plot, &[thirty]);
        entry_for(only_set(&sets), "lettuce-leaf").clone()
    }

    /// The tipburn figure is a note on the yield, which holds nothing back
    #[test]
    fn recommends_lettuce_over_its_tipburn_figure_and_says_so_on_the_yield() {
        let lettuce = lettuce_at_thirty(&site_fixture());
        let RecommendationVerdict::Recommended { estimate, .. } = &lettuce.outcome else {
            panic!("lettuce reads {}", verdict_of(&lettuce.outcome));
        };
        // leaf lettuce's floor is read from a trial, so no tier C caveat comes before the note
        assert_eq!(estimate.caveats[0].code, YieldCaveatCode::TipburnNote);
    }

    /// A spring of 27 C puts the same lettuce's climate fit under the line, a real limit, so it's
    /// marginal by its climate and the note stays on the yield
    #[test]
    fn holds_lettuce_back_by_a_real_limit_and_keeps_the_note() {
        let warm_spring = site_with(vec![json!({
            "normals": spread(
                site_json()["normals"].clone(),
                json!({ "monthlyMeanTempC": [-2, 0, 27, 27, 27, 27, 24, 23, 19, 12, 6, 0] }),
            ),
        })]);
        let lettuce = lettuce_at_thirty(&warm_spring);
        let RecommendationVerdict::Marginal {
            limiting, estimate, ..
        } = &lettuce.outcome
        else {
            panic!("lettuce reads {}", verdict_of(&lettuce.outcome));
        };
        assert_eq!(limiting.stage, PipelineStage::ClimateGate);
        assert_eq!(estimate.caveats[0].code, YieldCaveatCode::TipburnNote);
    }

    /// The order a passing crop's factors are read in: the climate's limb, the soil and water, the
    /// space, the companions. A pepper in a dry, shallow bed carries a water factor and a
    /// root-depth factor, and the water's comes first. A tomato there carries the root depth alone,
    /// which is how a shallow bed holds a passing crop back
    #[test]
    fn holds_a_passing_crop_back_on_the_first_factor_in_the_chain() {
        let (dry, bed) = dry_garden();
        let sets = run(
            &dry,
            &plot_fixture(vec![bed.clone()]),
            &[light("bed-a", 0.1)],
        );
        let set = only_set(&sets);
        let soil = soil_water_stage(need("pepper-sweet"), &bed, &dry).limiting;
        let space = space_stage(need("pepper-sweet"), &bed, &[], DEFAULT_TARGET_YEAR).limiting;
        assert_eq!(
            soil.as_ref()
                .map(|limiting| kind(&limiting.cause))
                .as_deref(),
            Some("water")
        );
        assert_eq!(
            space
                .as_ref()
                .map(|limiting| kind(&limiting.cause))
                .as_deref(),
            Some("root-depth")
        );
        assert_eq!(limiting_of(entry_for(set, "pepper-sweet")), soil.as_ref());
        let tomato_space = space_stage(need("tomato"), &bed, &[], DEFAULT_TARGET_YEAR).limiting;
        assert_eq!(soil_water_stage(need("tomato"), &bed, &dry).limiting, None);
        assert_eq!(limiting_of(entry_for(set, "tomato")), tomato_space.as_ref());
        assert_eq!(verdict_of(&entry_for(set, "tomato").outcome), "marginal");
    }

    /// The soil stage's drought penalty joins the companions' penalty in the competition term. In
    /// an empty bed no rule fires and no family clashes, so the term is the drought penalty alone
    #[test]
    fn adds_the_drought_penalty_to_the_competition_term() {
        let (dry, bed) = dry_garden();
        let sets = run(
            &dry,
            &plot_fixture(vec![bed.clone()]),
            &[light("bed-a", 0.1)],
        );
        let tomato = entry_for(only_set(&sets), "tomato");
        let drought = soil_water_stage(need("tomato"), &bed, &dry).drought_penalty;
        assert!(drought > 0.0);
        let score = score_in(&tomato.outcome).expect("tomato passes the gates");
        assert_eq!(score.competition_penalty, drought);
    }

    /// A brassica beside a legume: the legume is non-host green cover for it and a nitrogen source
    /// for a heavy feeder, so three grade A and B rules fire, and the cover rule's two
    /// preconditions are listed. A second copy of the cover rule under another id fires too, and
    /// its preconditions aren't listed twice
    #[test]
    fn lists_the_rules_that_fired_and_each_precondition_once() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture(
            "bed-a",
            vec![planting("bed-a", "lentil")],
        )]);
        let lights = [light("bed-a", 0.3)];
        let sets = run(&site, &plot, &lights);
        let kale = entry_for(only_set(&sets), "kale");
        assert_eq!(verdict_of(&kale.outcome), "recommended");
        let fired: Vec<&str> = kale
            .supporting_rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(
            fired,
            [
                "undersown-cover-host-finding",
                "legume-residual-nitrogen",
                "legume-same-season-transfer",
            ]
        );
        let preconditions = [
            "Undersow with a low non-host cover such as white clover",
            "Raise irrigation and fertility to offset cover-crop competition",
        ];
        assert_eq!(kale.requires_management, preconditions);

        let mut rules: Vec<CompanionRule> = companions().rules.clone();
        let copy = rules
            .iter()
            .find_map(|rule| match rule {
                CompanionRule::Scorable(scorable)
                    if scorable.id == "undersown-cover-host-finding" =>
                {
                    Some(scorable.clone())
                }
                _ => None,
            })
            .expect("the cover rule is scorable");
        rules.push(CompanionRule::Scorable(ScorableCompanionRule {
            id: "undersown-cover-host-finding-copy".to_owned(),
            ..copy
        }));
        let doubled = run_recommendation_pipeline(&PipelineInput {
            companion_rules: &rules,
            ..pipeline_input(&site, &plot, &lights)
        });
        let kale = entry_for(only_set(&doubled), "kale");
        assert_eq!(kale.supporting_rules.len(), 4);
        assert_eq!(kale.requires_management, preconditions);
    }

    #[test]
    fn skips_a_bed_the_plot_doesnt_hold() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let sets = run(&site, &plot, &[light("bed-z", 0.3), light("bed-a", 0.3)]);
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].bed_id, "bed-a");
        assert!(run(&site, &plot, &[light("bed-z", 0.3)]).is_empty());
    }

    #[test]
    fn reads_a_family_from_the_first_crop_with_the_id() {
        let family_of = family_lookup(catalog());
        assert_eq!(family_of("tomato").as_deref(), Some("Solanaceae"));
        assert_eq!(family_of(UNMATCHED), None);
        let twice = [
            need("tomato").clone(),
            Crop {
                taxonomy: CropTaxonomy {
                    family: "Rosaceae".to_owned(),
                    ..need("tomato").taxonomy.clone()
                },
                ..need("tomato").clone()
            },
        ];
        assert_eq!(
            family_lookup(&twice)("tomato").as_deref(),
            Some("Solanaceae")
        );
    }

    #[test]
    fn reads_a_perennials_size_at_year_five_and_marks_marginal_below_0_45() {
        assert_eq!(DEFAULT_TARGET_YEAR, 5.0);
        assert_eq!(MARGINAL_SCORE, 0.45);
    }
}

// What no TypeScript case checks: the plan

mod the_plan {
    use super::*;

    #[test]
    fn keeps_all_of_a_comfortable_fit_and_part_of_the_rest() {
        let fits = |slack_days: f64| calendar_confidence(&CalendarFeasibility::Fits { slack_days });
        assert_eq!(fits(0.0), TIGHT_FIT_CONFIDENCE);
        assert_eq!(fits(-12.0), TIGHT_FIT_CONFIDENCE);
        assert_eq!(
            fits(15.0),
            TIGHT_FIT_CONFIDENCE + (1.0 - TIGHT_FIT_CONFIDENCE) * 0.5
        );
        assert_eq!(fits(COMFORTABLE_SLACK_DAYS), 1.0);
        assert_eq!(
            calendar_confidence(&CalendarFeasibility::NeedsIndoorStart { weeks_before: 6.0 }),
            INDOOR_START_CONFIDENCE
        );
        assert_eq!(
            calendar_confidence(&CalendarFeasibility::NoThermalData),
            NO_THERMAL_CONFIDENCE
        );
        assert_eq!(
            (
                COMFORTABLE_SLACK_DAYS,
                TIGHT_FIT_CONFIDENCE,
                INDOOR_START_CONFIDENCE,
                NO_THERMAL_CONFIDENCE
            ),
            (30.0, 0.85, 0.8, 0.9)
        );
    }

    #[test]
    fn discounts_each_score_by_its_calendar_and_leaves_an_exclusion_at_minus_one() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let input = auto_input(&site, &plot, &[]);
        let plan = plan_bed(&input, &light("bed-a", 0.3));
        for crop_plan in &plan.ranked {
            let base = score_of(&crop_plan.recommendation);
            let expected = if base < 0.0 {
                -1.0
            } else {
                base * calendar_confidence(&crop_plan.calendar.feasibility)
            };
            assert_eq!(
                crop_plan.score, expected,
                "{}",
                crop_plan.recommendation.crop_id
            );
            assert_eq!(
                crop_plan.limiting.as_ref(),
                limiting_of(&crop_plan.recommendation)
            );
        }
    }

    #[test]
    fn reads_the_frost_level_it_is_given_and_the_twenty_percent_one_otherwise() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let lights = [light("bed-a", 0.3)];
        let default = auto_recommend(&auto_input(&site, &plot, &lights));
        assert_eq!(default.frost_percentile, P20);
        let named = auto_recommend(&AutoRecommendInput {
            frost_percentile: Some(P50),
            ..auto_input(&site, &plot, &lights)
        });
        assert_eq!(named.frost_percentile, P50);
        assert!(named.beds[0]
            .calendar
            .entries
            .iter()
            .all(|entry| { entry.frost_risk_percentile == P50 }));
        assert_eq!(keys_of(&default), ["frostPercentile", "beds"]);
        assert_eq!(keys_of(&default.beds[0]), ["bedId", "ranked", "calendar"]);
        assert_eq!(
            keys_of(&default.beds[0].ranked[0]),
            ["recommendation", "calendar", "limiting", "score"]
        );
    }

    #[test]
    fn leaves_a_bed_the_plot_doesnt_hold_with_its_calendar_and_no_ranking() {
        let site = site_fixture();
        let plot = plot_fixture(vec![bed_fixture("bed-a", vec![])]);
        let plan = plan_bed(&auto_input(&site, &plot, &[]), &light("bed-z", 0.3));
        assert_eq!(plan.bed_id, "bed-z");
        assert!(plan.ranked.is_empty());
        assert_eq!(plan.calendar.entries.len(), catalog().len());
    }
}

// What no TypeScript case checks: the native ranges and the surroundings' sentences

mod the_native_ranges {
    use super::*;

    /// Report B12a's table: no area answers nothing whatever the crop, an id the ranges lack and a
    /// crop with no accepted name answer nothing, a list answers whether it holds the area, and an
    /// empty list answers no for every area
    #[test]
    fn reads_the_three_answers_from_the_file_alone() {
        let ranges = native_ranges();
        assert_eq!(ranges.get("lemon"), Some(&Some(Vec::new())));
        assert_eq!(ranges.get("blackberry"), Some(&None));
        assert_eq!(ranges.get(UNMATCHED), None);
        assert_eq!(is_native_in("tomato", Some("PER"), ranges), Some(true));
        assert_eq!(is_native_in("tomato", Some("NWJ"), ranges), Some(false));
        assert_eq!(is_native_in("lemon", Some("NWJ"), ranges), Some(false));
        assert_eq!(is_native_in("blackberry", Some("NWJ"), ranges), None);
        assert_eq!(is_native_in(UNMATCHED, Some("NWJ"), ranges), None);
        assert_eq!(is_native_in("tomato", None, ranges), None);
    }

    #[test]
    fn matches_an_area_by_exact_string_equality() {
        let ranges = native_ranges();
        assert_eq!(is_native_in("tomato", Some("per"), ranges), Some(false));
        assert_eq!(is_native_in("tomato", Some("ZZZ"), ranges), Some(false));
        assert_eq!(is_native_in("blackberry", Some("ZZZ"), ranges), None);
    }

    #[test]
    fn holds_every_catalog_crop_with_empty_lists_apart_from_the_one_null() {
        let document: ResolvedNativeRanges =
            serde_json::from_str(NATIVE_RANGES).expect("the document reads");
        assert_eq!(document.format, "agv-native-ranges-resolved/1");
        assert_eq!(
            document.generated_from,
            "src/data/catalog/native-ranges.generated.ts"
        );
        let keys: Vec<&str> = document.ranges.keys().map(String::as_str).collect();
        let mut ids: Vec<&str> = catalog().iter().map(|crop| crop.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(keys, ids);
        let empty: Vec<&str> = document
            .ranges
            .iter()
            .filter(|(_, areas)| areas.as_ref().is_some_and(Vec::is_empty))
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(empty, ["grapefruit", "lemon", "lime", "orange"]);
        let unanswered: Vec<&str> = document
            .ranges
            .iter()
            .filter(|(_, areas)| areas.is_none())
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(unanswered, ["blackberry"]);
    }
}

mod the_surroundings_sentences {
    use super::*;

    #[test]
    fn writes_the_claim_the_typescript_writes() {
        assert_eq!(
            serde_json::to_value(surroundings_claim()).expect("the claim writes"),
            json!({
                "provenance": "unsourced",
                "value": { "open": 0.0, "partly-sheltered": 0.3, "overshadowed": 0.6 },
                "tier": null,
                "citations": [],
                "justification": "The share of open-sky light taken by what already surrounds a space (0 for open sky, 0.3 for a space shaded part of the day, 0.6 for one in shade most of the day) is a design choice of this app: the question offers three answers and no source tabulates a light share for any of them",
                "caveat": null,
            })
        );
        assert_eq!(
            serde_json::to_value(SiteExposure::PartlySheltered).expect("the answer writes"),
            json!("partly-sheltered")
        );
    }

    #[test]
    fn reads_out_what_each_card_took_word_for_word() {
        assert_eq!(
            surroundings_note(&card(PARTLY_SHELTERED), &[]).as_deref(),
            Some("Your answer that the space is shaded for part of the day takes about 30% off every figure here before the panels do. The map on the ground shows the panels' shade alone.")
        );
        assert_eq!(
            surroundings_note(&card(OVERSHADOWED), &[]).as_deref(),
            Some("Your answer that the space is in shade most of the day takes about 60% off every figure here before the panels do. The map on the ground shows the panels' shade alone.")
        );
        // a typed figure past 100 is held to the whole sky, and the sentence keeps the figure typed
        assert_eq!(
            surroundings_note(&typed(150.0, OPEN), &[]).as_deref(),
            Some("Your figure of 150% shade takes 150% off every figure here before the panels do. The map on the ground shows the panels' shade alone.")
        );
    }
}
