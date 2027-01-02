//! The season's support modules held to the TypeScript they were ported from.
//!
//! Every case of `src/simulation/evidence.test.ts`, `pests.test.ts` and `history.test.ts` is here
//! one to one, under the TypeScript's own names. Beside them, the draw and the hidden truth are
//! pinned to values read off the TypeScript, every grade of shipped rule goes through
//! `pest_suppression`, the borrowed effect is taken from an even and an odd number of peers, and
//! the simulation and economy types are round-tripped through JSON the TypeScript writes.
//!
//! The rules come from `data/companions.resolved.json` and the site from `fixtures/site.json`,
//! both read with `include_str!` because the library never reads a file. Each value read off the
//! TypeScript was printed by the `bun -e` command quoted beside it, run from the repository root

use std::collections::BTreeSet;
use std::sync::OnceLock;

use agv_agro::band::band_midpoint;
use agv_agro::cited::Cited;
use agv_agro::simulation::{
    code_of, crowding_of, heat_ratio, hidden_truth, history_by_year, is_pest_kind,
    measured_effect_like, pest_suppression, pest_yield_loss, pest_yield_loss_at_full_pressure,
    seasons_on_bed, trial_comparison, unit, untreated_pressure, Crowding, TrialComparison,
    PEST_KINDS, TRIALS_TO_REVEAL,
};
use agv_agro::types::{
    partition_companion_rules, Advice, ByPercentile, CompanionRule, EconomyInputs, EffectMetric,
    FolkloreCompanionRule, GardenPlot, InteractionKind, OutcomeKind, PartitionedCompanionRules,
    PaybackYears, PlantingOutcome, PriceInUse, ResolvedCompanions, ScorableCompanionRule,
    ScorableGrade, SeasonEconomy, SeasonGdd, SeasonRecord, SeasonReport, SimulationState, Site,
    Valence, YearChoice, YearSummary,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

const COMPANIONS: &str = include_str!("../../../data/companions.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");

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

/// `rules.scorable` in the TypeScript tests
fn scorable() -> &'static [ScorableCompanionRule] {
    &partitioned().scorable
}

/// `rule` in `pests.test.ts`: a rule of any grade, by id
fn rule(id: &str) -> &'static CompanionRule {
    companions()
        .rules
        .iter()
        .find(|entry| entry.core().id() == id)
        .unwrap_or_else(|| panic!("no companion rule {id}"))
}

/// `folklore` in `evidence.test.ts`
fn folklore(id: &str) -> &'static FolkloreCompanionRule {
    partitioned()
        .folklore
        .iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no folklore rule {id}"))
}

fn scorable_rule(id: &str) -> &'static ScorableCompanionRule {
    scorable()
        .iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no scorable rule {id}"))
}

/// The grade as a rule writes it, which is what the TypeScript reads as `rule.grade`
fn grade(rule: &CompanionRule) -> String {
    serde_json::to_value(rule).expect("a rule writes")["grade"]
        .as_str()
        .expect("a rule has a grade")
        .to_owned()
}

/// `toBeCloseTo(expected, digits)`: within half a unit of the last digit asked for
fn assert_close(actual: f64, expected: f64, digits: i32) {
    assert!(
        (expected - actual).abs() < 10f64.powi(-digits) / 2.0,
        "{actual} isn't {expected} to {digits} digits"
    );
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

/// Reads `json` as a `T` and writes it back, which has to give the same JSON
fn assert_round_trip<T: DeserializeOwned + Serialize>(json: &Value) -> T {
    let read: T = serde_json::from_value(json.clone())
        .unwrap_or_else(|error| panic!("{json} doesn't read: {error}"));
    let written = serde_json::to_value(&read).expect("it writes");
    assert_eq!(canonical(&written), canonical(json));
    read
}

// evidence.test.ts: a claim the evidence can't settle

#[test]
fn draws_in_zero_to_one_and_replays_exactly() {
    for index in 0..500 {
        let value = unit(index, 3, 7);
        assert!(
            (0.0..1.0).contains(&value),
            "unit({index}, 3, 7) is {value}"
        );
        assert_eq!(unit(index, 3, 7).to_bits(), value.to_bits());
    }
    let first = code_of("marigold-interplanted-nematode");
    let again = code_of("marigold-interplanted-nematode");
    assert_eq!(first, again);
    assert_ne!(code_of("a"), code_of("b"));
}

#[test]
fn is_true_in_some_gardens_and_false_in_others_and_never_changes_its_mind_in_one() {
    let untested = folklore("carrots-love-tomatoes");
    let answers: BTreeSet<bool> = (0..200).map(|seed| hidden_truth(untested, seed)).collect();
    assert_eq!(answers.len(), 2);
    let answer = hidden_truth(untested, 77);
    for _ in 0..20 {
        assert_eq!(hidden_truth(untested, 77), answer);
    }
}

#[test]
fn is_false_in_every_garden_once_a_paper_says_so() {
    let contradicted = folklore("aromatic-herbs-repel-pests");
    assert!(!contradicted.contradicted_by.is_empty());
    for seed in 0..200 {
        assert!(!hidden_truth(contradicted, seed), "seed {seed}");
    }
}

#[test]
fn borrows_a_measured_effect_of_its_own_kind_where_one_exists_and_none_where_none_does() {
    let nematode = folklore("marigold-interplanted-nematode");
    let like = measured_effect_like(nematode, scorable());
    let peers: Vec<&ScorableCompanionRule> = scorable()
        .iter()
        .filter(|rule| rule.kind == nematode.kind)
        .collect();
    if peers.is_empty() {
        assert_eq!(like, None);
    } else {
        let like = like.expect("a kind with measured rules borrows one");
        let mut midpoints: Vec<f64> = peers
            .iter()
            .map(|rule| band_midpoint(&rule.effect))
            .collect();
        midpoints.sort_by(f64::total_cmp);
        assert_eq!(
            band_midpoint(&like.effect),
            midpoints[(midpoints.len() - 1) / 2]
        );
    }
    let mut orphan = nematode.clone();
    orphan.kind = InteractionKind::PhenologicalComplementarity;
    assert_eq!(measured_effect_like(&orphan, scorable()), None);
}

#[test]
fn asks_for_whole_seasons_before_it_hands_over_the_literature() {
    // whole by its type, which is what `Number.isInteger` asks of the TypeScript's
    let seasons: u32 = TRIALS_TO_REVEAL;
    assert!(seasons > 1);
}

// evidence.test.ts: what a trial has to compare itself against

fn outcome(name: &str, kind: OutcomeKind, realized: f64, tried: &[&str]) -> PlantingOutcome {
    PlantingOutcome {
        bed_id: name.to_owned(),
        planting_id: name.to_owned(),
        crop_id: "carrot".to_owned(),
        kind,
        band: None,
        realized,
        pest_pressure: 0.0,
        drought_penalty: 0.0,
        companions: Vec::new(),
        tried: tried.iter().map(|id| (*id).to_owned()).collect(),
        explanation: String::new(),
        frost_cut_day: None,
    }
}

/// `typicalYear(siteFixture(), tmyFixture()).summary`, printed by
///
/// ```text
/// bun -e 'import { siteFixture, tmyFixture } from "./src/recommend/testkit.ts"; import { typicalYear } from "./src/simulation/year.ts"; console.log(JSON.stringify(typicalYear(siteFixture(), tmyFixture()).summary))'
/// ```
fn typical_year() -> Value {
    json!({
        "year": null,
        "label": "a typical year",
        "rainfallMm": 985,
        "rainMeasured": false,
        "referenceEtMm": 700,
        "waterIndex": 0.2,
        "waterLimited": false,
        "gddBase10C": 1600,
        "frostFreeDays": 155,
        "lastSpringFreeze": 125,
        "firstFallFreeze": 280,
        "heatDaysAbove30C": 12,
    })
}

fn report(season: u32, outcomes: Vec<PlantingOutcome>) -> SeasonReport {
    SeasonReport {
        season,
        year: serde_json::from_value::<YearSummary>(typical_year()).expect("the summary reads"),
        outcomes,
        harvest_index: None,
        energy_kwh: None,
        energy_share: None,
        advice: Advice {
            id: "status".to_owned(),
            text: String::new(),
            bed_id: None,
        },
        economy: None,
    }
}

const RULE: &str = "carrots-love-tomatoes";

#[test]
fn reads_the_beds_that_didnt_run_the_rule_off_the_same_seasons_and_leaves_the_dead_out() {
    let comparison = trial_comparison(
        &[
            report(
                1,
                vec![
                    outcome("a", OutcomeKind::Harvested, 0.8, &[RULE]),
                    outcome("b", OutcomeKind::Harvested, 0.6, &[RULE]),
                    outcome("c", OutcomeKind::Harvested, 0.4, &[]),
                    // a frosted bed never tried anything, and counting its zero against the claim
                    // would be answering a different question
                    outcome("d", OutcomeKind::Frosted, 0.0, &[]),
                    outcome("e", OutcomeKind::Refused, 0.0, &[]),
                ],
            ),
            // a season nobody ran it in stood in a different year's weather, so it stays out
            report(2, vec![outcome("f", OutcomeKind::Harvested, 0.1, &[])]),
        ],
        RULE,
    );
    assert_eq!(
        comparison,
        Some(TrialComparison {
            tried_mean: 0.7,
            tried_plantings: 2,
            without_mean: 0.4,
            without_plantings: 1,
        })
    );
}

#[test]
fn says_a_garden_left_no_bed_out_and_pretends_to_no_comparison() {
    let comparison = trial_comparison(
        &[report(
            1,
            vec![
                outcome("a", OutcomeKind::Harvested, 0.5, &[RULE]),
                outcome("b", OutcomeKind::Harvested, 0.7, &[RULE]),
            ],
        )],
        RULE,
    )
    .expect("a season ran the rule");
    assert_eq!(
        (comparison.tried_plantings, comparison.without_plantings),
        (2, 0)
    );
    assert_close(comparison.tried_mean, 0.6, 10);
}

#[test]
fn has_nothing_to_say_where_no_season_on_record_ran_the_rule() {
    assert_eq!(trial_comparison(&[], RULE), None);
    assert_eq!(
        trial_comparison(
            &[report(
                1,
                vec![outcome("a", OutcomeKind::Harvested, 0.5, &[])]
            )],
            RULE
        ),
        None
    );
    // tried is only ever set on a harvested outcome, and a stored one that says otherwise isn't
    // a season anybody ran it in
    assert_eq!(
        trial_comparison(
            &[report(
                1,
                vec![outcome("a", OutcomeKind::Frosted, 0.0, &[RULE])]
            )],
            RULE
        ),
        None
    );
}

// pests.test.ts: pests press on what is planted around a bed

/// `FAMILY` in `pests.test.ts`
fn family_of(id: &str) -> Option<String> {
    match id {
        "tomato" => Some("Solanaceae".to_owned()),
        "carrot" => Some("Apiaceae".to_owned()),
        "bean" => Some("Fabaceae".to_owned()),
        _ => None,
    }
}

/// `planting` in `pests.test.ts`
fn planting(bed_id: &str, crop_id: &str) -> Value {
    json!({
        "id": format!("{bed_id}-{crop_id}"),
        "bedId": bed_id,
        "cropId": crop_id,
        "cultivarId": null,
        "role": "target-crop",
        "tier": "herb-ground",
        "sowDay": 140,
        "harvestStartDay": 220,
        "harvestEndDay": 260,
        "plantCount": 6,
    })
}

/// `bedFixture(id, { plantings })` from `src/recommend/testkit.ts`: 4 by 3 m of loam on drip
fn bed_fixture(id: &str, plantings: Vec<Value>) -> Value {
    json!({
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
    })
}

/// `plotFixture(beds)` from the testkit: a 20 m square on grass with no arrays
fn plot_fixture(beds: Vec<Value>) -> GardenPlot {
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

#[test]
fn leaves_a_lone_bed_on_bare_ground_fully_exposed_because_bare_ground_isnt_green() {
    let plot = plot_fixture(vec![bed_fixture("a", vec![planting("a", "tomato")])]);
    assert_eq!(crowding_of(&plot, "Solanaceae", &family_of).crowding, 1.0);
}

#[test]
fn eases_as_the_green_area_around_it_stops_being_its_own_family() {
    let plot = plot_fixture(vec![
        bed_fixture("a", vec![planting("a", "tomato")]),
        bed_fixture("b", vec![planting("b", "carrot")]),
        bed_fixture("c", vec![planting("c", "bean")]),
        bed_fixture("d", vec![]),
    ]);
    let reading = crowding_of(&plot, "Solanaceae", &family_of);
    assert_close(reading.crowding, 1.0 / 3.0, 5);
    // the empty bed is bare, and bare dilutes nothing
    assert_close(reading.green_area_m2, 36.0, 5);
}

#[test]
fn doesnt_count_a_neighbor_of_the_same_family_as_dilution() {
    let plot = plot_fixture(vec![
        bed_fixture("a", vec![planting("a", "tomato")]),
        bed_fixture("b", vec![planting("b", "tomato")]),
    ]);
    assert_eq!(crowding_of(&plot, "Solanaceae", &family_of).crowding, 1.0);
}

#[test]
fn weights_a_mixed_bed_by_the_share_of_its_plantings_that_are_the_host() {
    let plot = plot_fixture(vec![bed_fixture(
        "a",
        vec![planting("a", "tomato"), planting("a", "carrot")],
    )]);
    assert_close(
        crowding_of(&plot, "Solanaceae", &family_of).crowding,
        0.5,
        5,
    );
}

/// `site` with this many degree-days over 10 C at every frost risk
fn with_heat(site: &Site, base_10c: f64) -> Site {
    let season = SeasonGdd {
        base_10c,
        ..site.season_gdd.p20
    };
    Site {
        season_gdd: ByPercentile {
            p10: season,
            p20: season,
            p30: season,
            p40: season,
            p50: season,
        },
        ..site.clone()
    }
}

#[test]
fn scales_with_the_heat_the_year_gives_the_pests_against_the_site_typical_year() {
    let typical: Site = serde_json::from_str(SITE).expect("site.json reads");
    let hot = with_heat(&typical, typical.season_gdd.p20.base_10c * 1.5);
    assert_close(heat_ratio(&hot, &typical), 1.5, 5);
    assert_close(heat_ratio(&typical, &typical), 1.0, 5);
    assert_close(untreated_pressure(0.5, 1.5), 0.75, 5);
    assert_eq!(untreated_pressure(0.9, 1.5), 1.0);
}

/// The claim's JSON, as the TypeScript writes it, printed by
///
/// ```text
/// bun -e 'import { PEST_YIELD_LOSS_AT_FULL_PRESSURE } from "./src/simulation/pests.ts"; console.log(JSON.stringify(PEST_YIELD_LOSS_AT_FULL_PRESSURE))'
/// ```
#[test]
fn takes_a_declared_unsourced_share_of_the_harvest_at_full_pressure() {
    let claim = pest_yield_loss_at_full_pressure();
    assert!(matches!(claim, Cited::Unsourced { .. }));
    assert_close(pest_yield_loss(1.0), *claim.value(), 5);
    assert_eq!(pest_yield_loss(0.0), 0.0);
    assert_eq!(
        serde_json::to_value(&claim).expect("the claim writes"),
        json!({
            "provenance": "unsourced",
            "value": 0.4,
            "tier": null,
            "citations": [],
            "justification": "The companion rules measure pest density, and no cited source converts a density into a share of harvest lost. Four tenths of a crop at full pressure is a scale chosen so that a bed hemmed in by its own family still brings something in",
            "caveat": null,
        })
    );
}

// pests.test.ts: a rule about pests is applied to pests, by what its evidence is

#[test]
fn applies_a_measured_pest_density_band_as_measured_and_only_for_a_pest_kind() {
    let undersown = rule("undersown-cover-host-finding");
    let CompanionRule::Scorable(measured) = undersown else {
        panic!("undersown-cover-host-finding is grade A");
    };
    assert_eq!(measured.grade, ScorableGrade::A);
    assert!(is_pest_kind(measured.kind));
    assert_close(
        pest_suppression(undersown, scorable(), 1),
        band_midpoint(&measured.effect),
        5,
    );
    let ler = rule("ler-cereal-legume");
    assert!(!is_pest_kind(ler.core().kind()));
    assert_eq!(pest_suppression(ler, scorable(), 1), 1.0);
}

#[test]
fn refuses_the_enemy_abundance_figure_which_points_the_wrong_way() {
    let enemies = rule("insectary-strip-enemy-abundance");
    assert_eq!(grade(enemies), "A");
    assert_eq!(pest_suppression(enemies, scorable(), 1), 1.0);
    let suppression = rule("insectary-pest-suppression");
    assert_eq!(grade(suppression), "B");
    assert!(pest_suppression(suppression, scorable(), 1) < 1.0);
}

#[test]
fn lets_a_mechanism_with_no_measured_effect_do_nothing_the_numbers_can_see() {
    let marigold = rule("marigold-cover-nematode");
    assert_eq!(grade(marigold), "C");
    for seed in 0..10 {
        assert_eq!(pest_suppression(marigold, scorable(), seed), 1.0);
    }
}

#[test]
fn lets_an_untested_claim_work_in_the_gardens_where_its_true_at_a_measured_size() {
    let folklore = rule("marigold-interplanted-nematode");
    assert_eq!(grade(folklore), "E");
    let outcomes: BTreeSet<u64> = (0..60)
        .map(|seed| pest_suppression(folklore, scorable(), seed).to_bits())
        .collect();
    // one for the gardens where it's false, and one measured multiplier where it's true. Or
    // one alone where the corpus holds no measured rule of its kind to borrow from
    assert!(outcomes.len() <= 2);
    for value in outcomes.into_iter().map(f64::from_bits) {
        assert!(value > 0.0 && value <= 1.0, "{value}");
    }
}

#[test]
fn never_lets_a_contradicted_claim_work() {
    let contradicted = rule("aromatic-herbs-repel-pests");
    for seed in 0..40 {
        assert_eq!(pest_suppression(contradicted, scorable(), seed), 1.0);
    }
}

// history.test.ts: what the ground remembers

const BED: &str = "bed-a";
const OTHER: &str = "bed-b";
const TOMATO: &str = "tomato";
const CARROT: &str = "carrot";

fn record(season: u32, bed_id: &str, crop_id: &str) -> SeasonRecord {
    SeasonRecord {
        season,
        year: Some(2020 + season),
        bed_id: bed_id.to_owned(),
        crop_id: crop_id.to_owned(),
        harvested: true,
    }
}

fn records() -> Vec<SeasonRecord> {
    vec![
        record(1, BED, TOMATO),
        record(1, OTHER, CARROT),
        record(2, BED, CARROT),
        record(4, BED, TOMATO),
    ]
}

#[test]
fn keys_one_bed_past_seasons_by_number_and_leaves_the_other_bed_out() {
    let history = history_by_year(&records(), BED, 5);
    assert_eq!(history.keys().copied().collect::<Vec<u32>>(), [1, 2, 4]);
    assert_eq!(history[&1], [TOMATO]);
    assert_eq!(history[&2], [CARROT]);
    assert_eq!(history[&4], [TOMATO]);
}

#[test]
fn never_includes_the_season_being_planted_which_would_rotate_a_crop_against_itself() {
    let history = history_by_year(&records(), BED, 4);
    assert!(!history.contains_key(&4));
    assert_eq!(history.keys().copied().collect::<Vec<u32>>(), [1, 2, 3]);
}

#[test]
fn anchors_the_season_just_gone_with_an_empty_entry_so_a_long_gap_is_counted_in_full() {
    let history = history_by_year(&records(), BED, 9);
    assert_eq!(history.get(&8), Some(&Vec::new()));
    assert!(history_by_year(&[], BED, 1).is_empty());
}

#[test]
fn counts_the_seasons_a_family_has_been_taken_off_a_bed_however_many_plantings_each_held() {
    let family_of = |id: &str| -> Option<String> {
        Some(
            if id == TOMATO {
                "Solanaceae"
            } else {
                "Apiaceae"
            }
            .to_owned(),
        )
    };
    assert_eq!(seasons_on_bed(&records(), BED, &family_of, "Solanaceae"), 2);
    assert_eq!(seasons_on_bed(&records(), BED, &family_of, "Apiaceae"), 1);
    assert_eq!(
        seasons_on_bed(&records(), OTHER, &family_of, "Solanaceae"),
        0
    );
}

// the draw, pinned to the TypeScript's values

/// Printed by
///
/// ```text
/// bun -e 'import { codeOf, unit } from "./src/simulation/evidence.ts"; console.log(unit(1, 2, 3), unit(0, 0, 0), unit(-5, 7, 11), unit(3000000000, 1, 11), codeOf("tomato"), codeOf(""), codeOf("jalapeño"), codeOf("\u{20BB7}"))'
/// ```
///
/// as `0.5008470041211694 0 0.667783543933183 0.3790557107422501 -868130806 0 -867183297 1773493`
#[test]
fn the_draw_and_the_string_code_give_the_values_the_typescript_gives() {
    assert_eq!(unit(1, 2, 3), 0.5008470041211694);
    assert_eq!(unit(0, 0, 0), 0.0);
    assert_eq!(unit(-5, 7, 11), 0.667783543933183);
    // a seed past `i32::MAX`, as `>>> 0` leaves one, which `Math.imul` reads as negative
    assert_eq!(unit(3_000_000_000_u32 as i32, 1, 11), 0.3790557107422501);
    assert_eq!(code_of("tomato"), -868_130_806);
    assert_eq!(code_of(""), 0);
    // one UTF-16 unit for the n with a tilde, and two surrogates for a character past the Basic
    // Multilingual Plane, where counting code points would give 134071
    assert_eq!(code_of("jalapeño"), -867_183_297);
    assert_eq!(code_of("\u{20BB7}"), 1_773_493);
}

/// The seeds below 32 at which `carrots-love-tomatoes` is true, and its answer at a seed past
/// `i32::MAX`, printed by
///
/// ```text
/// bun -e 'import { hiddenTruth } from "./src/simulation/evidence.ts"; import { loadCompanionRules, partitionCompanionRules } from "./src/data/companions.ts"; const { folklore } = partitionCompanionRules(await loadCompanionRules()); const rule = folklore.find((entry) => entry.id === "carrots-love-tomatoes"); console.log(Array.from({ length: 32 }, (_, seed) => seed).filter((seed) => hiddenTruth(rule, seed)).join(" "), hiddenTruth(rule, 3000000000))'
/// ```
///
/// as `1 3 6 8 10 14 15 20 21 22 25 27 31 false`
#[test]
fn a_claim_is_true_at_the_seeds_the_typescript_finds_it_true_at() {
    let carrots = folklore("carrots-love-tomatoes");
    let true_at: Vec<u32> = (0..32)
        .filter(|seed| hidden_truth(carrots, *seed))
        .collect();
    assert_eq!(true_at, [1, 3, 6, 8, 10, 14, 15, 20, 21, 22, 25, 27, 31]);
    assert!(!hidden_truth(carrots, 3_000_000_000));
}

// every grade of shipped rule through the pest term

/// `pestSuppression(rule, rules.scorable, 1)` for each rule, and the borrowed multiplier for seeds
/// 0 to 15, printed by
///
/// ```text
/// bun -e 'import { pestSuppression } from "./src/simulation/pests.ts"; import { loadCompanionRules, partitionCompanionRules } from "./src/data/companions.ts"; const rules = partitionCompanionRules(await loadCompanionRules()); const all = [...rules.scorable, ...rules.experimental, ...rules.folklore]; const rule = (id) => all.find((entry) => entry.id === id); for (const id of ["undersown-cover-host-finding", "insectary-strip-enemy-abundance", "ler-cereal-legume", "insectary-pest-suppression", "trap-crop-managed", "desmodium-interception", "marigold-cover-nematode", "nasturtium-aphid-sink", "carrots-love-tomatoes", "marigold-interplanted-nematode", "aromatic-herbs-repel-pests"]) console.log(id, rule(id).grade, pestSuppression(rule(id), rules.scorable, 1)); const borrowed = { ...rule("marigold-interplanted-nematode"), kind: "host-finding-disruption" }; console.log(Array.from({ length: 16 }, (_, seed) => pestSuppression(borrowed, rules.scorable, seed)).join(" "))'
/// ```
#[test]
fn every_grade_of_rule_acts_on_pests_as_the_typescript_has_it_act() {
    assert_eq!(
        serde_json::to_value(PEST_KINDS).expect("the kinds write"),
        json!([
            "host-finding-disruption",
            "trap-crop",
            "natural-enemy-provision",
            "nematode-suppression",
            "repellent-volatile",
        ])
    );
    for (id, expected_grade, expected) in [
        ("undersown-cover-host-finding", "A", 0.5),
        ("insectary-strip-enemy-abundance", "A", 1.0),
        ("ler-cereal-legume", "A", 1.0),
        ("insectary-pest-suppression", "B", 0.825),
        ("trap-crop-managed", "B", 0.7),
        ("desmodium-interception", "B", 0.35),
        ("marigold-cover-nematode", "C", 1.0),
        ("nasturtium-aphid-sink", "C", 1.0),
        ("carrots-love-tomatoes", "D", 1.0),
        ("marigold-interplanted-nematode", "E", 1.0),
        ("aromatic-herbs-repel-pests", "E", 1.0),
    ] {
        let found = rule(id);
        assert_eq!(grade(found), expected_grade, "{id}");
        assert_eq!(pest_suppression(found, scorable(), 1), expected, "{id}");
    }

    // the grade E claim given a kind the corpus measured: where it's true it borrows the middle
    // of the three host-finding rules, 0.35, 0.5 and 0.6, and where it's false it does nothing
    let mut borrowed = folklore("marigold-interplanted-nematode").clone();
    borrowed.kind = InteractionKind::HostFindingDisruption;
    let borrowed = CompanionRule::Folklore(borrowed);
    let by_seed: Vec<f64> = (0..16)
        .map(|seed| pest_suppression(&borrowed, scorable(), seed))
        .collect();
    assert_eq!(
        by_seed,
        [0.5, 1.0, 1.0, 0.5, 1.0, 1.0, 0.5, 1.0, 1.0, 0.5, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]
    );
}

#[test]
fn a_borrowed_effect_is_the_median_of_an_odd_count_and_the_lower_middle_of_an_even_one() {
    // three host-finding rules sort to 0.35, 0.5 and 0.6, and the middle one is undersown's
    let undersown = scorable_rule("undersown-cover-host-finding");
    assert_eq!(measured_effect_like(undersown, scorable()), Some(undersown));
    // two root-niche rules sort to 1.2 and 1.27, and the lower is the three sisters'. The acid
    // guild's notes say it adds no bonus, so a copy of it without them asks
    let mut root_niche = folklore("acid-guild-blueberry-lingonberry").clone();
    root_niche.notes = None;
    assert_eq!(
        measured_effect_like(&root_niche, scorable()),
        Some(scorable_rule("three-sisters-root-foraging"))
    );
    // one peer is its own median, and no peer is no median. Handed every measured rule, the
    // sweetfern claim finds the one legume transfer, which the season never hands it, since that
    // figure isn't a harvest
    let sweetfern = folklore("sweetfern-nitrogen-to-blueberry");
    assert_eq!(
        measured_effect_like(sweetfern, scorable()),
        Some(scorable_rule("legume-same-season-transfer"))
    );
    assert_eq!(measured_effect_like(sweetfern, []), None);

    // two bands with one midpoint keep the order they came in, since the sort is stable
    let mut narrow = undersown.clone();
    narrow.effect.interval.lower = 0.4;
    narrow.effect.interval.upper = 0.6;
    assert_eq!(
        band_midpoint(&narrow.effect),
        band_midpoint(&undersown.effect)
    );
    assert_eq!(
        measured_effect_like(undersown, [&narrow, undersown]),
        Some(&narrow)
    );
    assert_eq!(
        measured_effect_like(undersown, [undersown, &narrow]),
        Some(undersown)
    );
}

/// The acid guild's notes say the soil its two shrubs share is already a pH term, so the rule adds
/// no second bonus: a true claim of it borrows nothing, from every rule of its kind or any. A
/// clause that says the same in other words does the same, and a note about a bonus that isn't
/// one of its own doesn't
#[test]
fn a_claim_whose_notes_say_it_adds_no_bonus_borrows_nothing() {
    let acid_guild = folklore("acid-guild-blueberry-lingonberry");
    assert!(acid_guild
        .notes
        .as_deref()
        .is_some_and(|notes| notes.contains("adds no second bonus")));
    assert_eq!(measured_effect_like(acid_guild, scorable()), None);
    let sisters = scorable_rule("three-sisters-root-foraging");
    assert_eq!(measured_effect_like(acid_guild, [sisters]), None);

    let mut reworded = acid_guild.clone();
    reworded.notes = Some("Traditional, and the rule adds no bonus of its own".to_owned());
    assert_eq!(measured_effect_like(&reworded, scorable()), None);
    reworded.notes = Some(
        "Corn is shade-susceptible, so the light gate runs before this bonus can apply".to_owned(),
    );
    assert_eq!(measured_effect_like(&reworded, scorable()), Some(sisters));
    // the two words in different sentences say nothing about a bonus of its own
    reworded.notes =
        Some("Labor adds no more than a weeding. The bonus is the LER rule's".to_owned());
    assert_eq!(measured_effect_like(&reworded, scorable()), Some(sisters));
}

/// A claim that states a valence borrows only from rules of that valence. A folklore claim states
/// none, so its sign is kept by the rules the season hands over, and a measured rule passed as the
/// claim keeps its own
#[test]
fn a_claim_that_states_a_sign_borrows_only_from_rules_of_that_sign() {
    let undersown = scorable_rule("undersown-cover-host-finding");
    let mut harmful = undersown.clone();
    harmful.id = "harmful-host-finding".to_owned();
    harmful.valence = Valence::Negative;
    assert_eq!(
        measured_effect_like(undersown, [&harmful, undersown]),
        Some(undersown)
    );
    assert_eq!(
        measured_effect_like(&harmful, [&harmful, undersown]),
        Some(&harmful)
    );
    assert_eq!(measured_effect_like(&harmful, [undersown]), None);
}

// branches the shipped rules and the TypeScript's cases never reach

/// The heat floor, a pest-kind rule measuring a harvest, and a borrowed size among rules on both
/// sides of one, printed by
///
/// ```text
/// bun -e 'import { heatRatio, pestSuppression } from "./src/simulation/pests.ts"; import { siteFixture } from "./src/recommend/testkit.ts"; import { loadCompanionRules, partitionCompanionRules } from "./src/data/companions.ts"; const rules = partitionCompanionRules(await loadCompanionRules()); const all = [...rules.scorable, ...rules.experimental, ...rules.folklore]; const rule = (id) => all.find((entry) => entry.id === id); const site = siteFixture(); const at = (base10C) => ({ ...site, seasonGdd: { ...site.seasonGdd, base10C } }); const enemies = rule("insectary-strip-enemy-abundance"); const fewer = { ...enemies, id: "fewer-enemies", effect: { ...enemies.effect, interval: { lower: 1.5, upper: 1.9 } } }; console.log(heatRatio(at(30), at(0)), heatRatio(at(30), at(0.5)), pestSuppression({ ...rule("undersown-cover-host-finding"), effectMetric: "yield-pct" }, rules.scorable, 1), pestSuppression({ ...rule("marigold-interplanted-nematode"), kind: "natural-enemy-provision" }, [enemies, fewer, rule("insectary-pest-suppression")], 0))'
/// ```
///
/// as `30 30 1 0.825`
#[test]
fn the_pest_terms_hold_where_the_shipped_rules_never_lead() {
    // a typical year with less than one degree-day above 10 C is read as one
    let site: Site = serde_json::from_str(SITE).expect("site.json reads");
    let at = |base_10c: f64| with_heat(&site, base_10c);
    assert_eq!(heat_ratio(&at(30.0), &at(0.0)), 30.0);
    assert_eq!(heat_ratio(&at(30.0), &at(0.5)), 30.0);

    // a plot with nothing planted has nothing to lose a fly in
    let bare = plot_fixture(vec![bed_fixture("a", vec![])]);
    assert_eq!(
        crowding_of(&bare, "Solanaceae", &family_of),
        Crowding {
            crowding: 1.0,
            host_area_m2: 0.0,
            green_area_m2: 0.0,
        }
    );

    // a measured rule of a pest kind whose figure is a harvest leaves the pests alone
    let mut harvest = scorable_rule("undersown-cover-host-finding").clone();
    harvest.effect_metric = EffectMetric::YieldPct;
    let harvest = CompanionRule::Scorable(harvest);
    assert_eq!(pest_suppression(&harvest, scorable(), 1), 1.0);

    // a true claim borrows only from the rules below one: the median of all three below would be
    // the second enemy count's 1.7, and the one rule below one is at 0.825
    let enemies = scorable_rule("insectary-strip-enemy-abundance");
    let mut fewer = enemies.clone();
    fewer.id = "fewer-enemies".to_owned();
    fewer.effect.interval.lower = 1.5;
    fewer.effect.interval.upper = 1.9;
    let peers = [
        enemies.clone(),
        fewer,
        scorable_rule("insectary-pest-suppression").clone(),
    ];
    let mut claim = folklore("marigold-interplanted-nematode").clone();
    claim.kind = InteractionKind::NaturalEnemyProvision;
    assert!(hidden_truth(&claim, 0));
    let claim = CompanionRule::Folklore(claim);
    assert_eq!(pest_suppression(&claim, &peers, 0), 0.825);
}

#[test]
fn an_empty_control_group_means_zero() {
    let comparison = trial_comparison(
        &[report(
            1,
            vec![outcome("a", OutcomeKind::Harvested, 0.5, &[RULE])],
        )],
        RULE,
    )
    .expect("a season ran the rule");
    assert_eq!(comparison.without_plantings, 0);
    assert_eq!(comparison.without_mean, 0.0);
}

#[test]
fn a_season_counts_once_however_many_plantings_of_the_family_it_held() {
    let mut doubled = records();
    doubled.push(record(4, BED, TOMATO));
    let family_of = |id: &str| -> Option<String> {
        Some(
            if id == TOMATO {
                "Solanaceae"
            } else {
                "Apiaceae"
            }
            .to_owned(),
        )
    };
    assert_eq!(seasons_on_bed(&doubled, BED, &family_of, "Solanaceae"), 2);
}

// the simulation and economy types, round-tripped

/// `SeasonEconomy` for a 5 kW DC array that made 6000 kWh at an 18.5 cent New Jersey price for
/// 2024, as `src/simulation/season.ts` assembles it from `src/data/economy.ts`, printed by
///
/// ```text
/// bun -e 'import { buildCostUsdBand, electricityValue, paybackOf, priceInUse, typedCostOf } from "./src/data/economy.ts"; import { EIA_ATTRIBUTION, RETAIL_PRICE_CAVEAT } from "./src/data/retail-price.ts"; import { citedVerbatim } from "./src/types/cited.ts"; const retail = { usdPerKwh: citedVerbatim(0.185, "B", ["eia-electric-power-monthly-5-6-a"], RETAIL_PRICE_CAVEAT), stateCode: "NJ", year: 2024, sourceLabel: EIA_ATTRIBUTION }; for (const typed of [{ perKwh: null, currency: "USD", installedCost: null }, { perKwh: 0.31, currency: "EUR", installedCost: 9000 }]) { const buildCostUsd = buildCostUsdBand(5); const price = priceInUse(typed, retail); const installedCost = typedCostOf(typed); const value = electricityValue(6000, price); console.log(JSON.stringify({ buildCostUsd, installedCost, electricityValue: value, price, paybackYears: paybackOf(buildCostUsd, installedCost, value, price), managementTasks: [] }, null, 2)) }'
/// ```
///
/// The first economy it prints is this one. The second differs in the four fields
/// `typed_economy` sets
const BENCHMARK_ECONOMY: &str = r#"{
  "buildCostUsd": {
    "provenance": "derived",
    "value": {
      "interval": {
        "lower": 9150,
        "upper": 11650
      },
      "confidence": 0.8,
      "intervalKind": "range",
      "dominantSource": "mount-structure",
      "contributions": [
        {
          "source": "mount-structure",
          "halfWidthFraction": 0.1201923076923077,
          "note": "The three PV + crops structures are $1.83, $2.09 and $2.33 per watt DC, and nothing in this app decides which one a garden array is"
        }
      ]
    },
    "tier": "B",
    "citations": [
      "horowitz2020-dual-use-capital-costs"
    ],
    "derivation": "5.00 kW DC times 1000 watts per kilowatt, times $1.83 and $2.33 per watt DC for the two ends",
    "caveat": "It covers installed cost only, in 2020 US dollars, with no financing, operations or revenue. It’s a 500 kW benchmark averaged over eight US states. The smallest system it models is 200 kW, and cost per watt rises as size falls. A garden is smaller than anything on the report’s size curve, so it costs more per watt by an amount the report doesn’t give. The report calls its PV + crop inputs the most uncertain it has. A US benchmark is applied wherever the array is, with nothing to show it holds outside the US"
  },
  "installedCost": null,
  "electricityValue": 1110,
  "price": {
    "usdPerKwh": {
      "provenance": "verbatim",
      "value": 0.185,
      "tier": "B",
      "citations": [
        "eia-electric-power-monthly-5-6-a"
      ],
      "caveat": "A retail price is what a kilowatt-hour costs to buy. An exported kilowatt-hour earns less under net metering caps, time-of-use rates and export tariffs. None of those three is modeled in this app, so a year’s electricity value assumes every kilowatt-hour generated displaces one that would have been bought. The figure is a state-wide, year-long average, and no household is billed at exactly that rate"
    },
    "stateCode": "NJ",
    "year": 2024,
    "sourceLabel": "U.S. Energy Information Administration, Electricity Data Browser, average retail price of electricity, residential, annual"
  },
  "paybackYears": {
    "provenance": "derived",
    "value": {
      "interval": {
        "lower": 8.243243243243244,
        "upper": 10.495495495495495
      },
      "confidence": 0.8,
      "intervalKind": "range",
      "dominantSource": "mount-structure",
      "contributions": [
        {
          "source": "mount-structure",
          "halfWidthFraction": 0.1201923076923077,
          "note": "The three PV + crops structures are $1.83, $2.09 and $2.33 per watt DC, and nothing in this app decides which one a garden array is"
        }
      ]
    },
    "tier": "B",
    "citations": [
      "horowitz2020-dual-use-capital-costs"
    ],
    "derivation": "The build-cost band divided by $1110.00 of electricity in one year",
    "caveat": "Simple payback: no discount rate, no panel degradation and no operations cost are applied, because no cited source gives any of the three. It uses this year’s electricity price for every year. It doesn’t count the ground the array needed"
  },
  "managementTasks": []
}"#;

fn benchmark_economy() -> Value {
    serde_json::from_str(BENCHMARK_ECONOMY).expect("the economy is JSON")
}

/// The second economy the command above prints: a 0.31 EUR tariff and 9000 EUR typed for the
/// panels, with the payback the typed cost's point
fn typed_economy() -> Value {
    let mut economy = benchmark_economy();
    economy["installedCost"] = json!({ "sourceId": "user", "amount": 9000, "currency": "EUR" });
    economy["electricityValue"] = json!(1860);
    economy["price"] = json!({ "sourceId": "user", "perKwh": 0.31, "currency": "EUR" });
    economy["paybackYears"] = json!({ "sourceId": "user", "years": 4.838709677419355 });
    economy
}

/// A season of 2019 with a frost that cut the tomato's picking short, the carrot harvested
/// whole and the bean frosted, its sentences the TypeScript's templates filled in by hand
fn measured_report(economy: Option<Value>) -> Value {
    let band = |lower: f64, upper: f64| {
        json!({
            "interval": { "lower": lower, "upper": upper },
            "confidence": 0.95,
            "intervalKind": "confidence",
            "dominantSource": "crop-response",
            "contributions": [{
                "source": "crop-response",
                "halfWidthFraction": 0.3,
                "note": "The crop group's 95 percent confidence interval, from Laub et al. 2022 Table S2. Prediction intervals are drawn in the paper’s Fig. 3 and aren't tabulated, so this band is the confidence interval",
            }],
        })
    };
    let mut report = json!({
        "season": 2,
        "year": {
            "year": 2019,
            "label": "2019",
            "rainfallMm": 1121.6,
            "rainMeasured": true,
            "referenceEtMm": 744.2,
            "waterIndex": 0.14,
            "waterLimited": false,
            "gddBase10C": 1714.5,
            "frostFreeDays": 162,
            "lastSpringFreeze": 118,
            "firstFallFreeze": 280,
            "heatDaysAbove30C": 17,
        },
        "outcomes": [
            {
                "bedId": "bed-a",
                "plantingId": "bed-a-tomato",
                "cropId": "tomato",
                "kind": "harvested",
                "band": band(0.58, 1.12),
                "realized": 0.74,
                "pestPressure": 0.18,
                "droughtPenalty": 0,
                "companions": ["undersown-cover-host-finding"],
                "tried": ["basil-improves-tomato-flavor"],
                "explanation": "about 75% of full yield: a random draw within the published range for 28% shade. The harvest runs to day 300 and the first fall frost came on day 280, which cut it short. The yield drawn still counts the whole harvest window, with nothing taken off for the days lost. Pests took 7%. A companion planting cut pest pressure to 50% of the untreated level",
                "frostCutDay": 280,
            },
            {
                "bedId": "bed-b",
                "plantingId": "bed-b-carrot",
                "cropId": "carrot",
                "kind": "harvested",
                "band": band(0.47, 0.93),
                "realized": 0.61,
                "pestPressure": 0.04,
                "droughtPenalty": 0,
                "companions": [],
                "tried": [],
                "explanation": "about 60% of full yield: a random draw within the published range for 28% shade",
            },
            {
                "bedId": "bed-c",
                "plantingId": "bed-c-bean",
                "cropId": "bean",
                "kind": "frosted",
                "band": null,
                "realized": 0,
                "pestPressure": 0,
                "droughtPenalty": 0,
                "companions": [],
                "tried": [],
                "explanation": "The first fall frost came on day 280, before a harvest that starts on day 290",
            },
        ],
        "harvestIndex": 0.45,
        "energyKwh": 6000,
        "energyShare": 0.62,
        "advice": {
            "id": "frosted",
            "text": "1 planting lost to frost. The last spring frost fell on day 118 of the year and the first fall frost on day 280. Sow later, harvest earlier, or choose a frost-hardy crop.",
            "bedId": "bed-c",
        },
    });
    if let Some(economy) = economy {
        report["economy"] = economy;
    }
    report
}

#[test]
fn a_season_report_reads_and_writes_back_unchanged_with_and_without_its_economy() {
    let mut economy = benchmark_economy();
    economy["managementTasks"] = json!([
        "Undersow with a low non-host cover such as white clover",
        "Raise irrigation and fertility to offset cover-crop competition",
    ]);
    let with = measured_report(Some(economy));
    let report: SeasonReport = assert_round_trip(&with);
    assert_eq!(report.year.year, Some(2019));
    assert_eq!(report.outcomes[0].frost_cut_day, Some(280.0));
    // the other two have no frost cut, and the round trip above holds them to writing no key
    assert_eq!(report.outcomes[1].frost_cut_day, None);
    assert_eq!(report.outcomes[2].band, None);
    assert!(report.economy.is_some());

    // a report saved before the economy existed reads back with none, and writes no key for it
    let without = measured_report(None);
    let report: SeasonReport = assert_round_trip(&without);
    assert_eq!(report.economy, None);

    // and the whole state a garden persists, around both reports and a typical-year one
    let typical = json!({
        "season": 1,
        "year": typical_year(),
        "outcomes": [],
        "harvestIndex": null,
        "energyKwh": null,
        "energyShare": null,
        "advice": {
            "id": "plant",
            "text": "Nothing is planted. Put a crop in a bed, then run a season.",
            "bedId": null,
        },
    });
    let state: SimulationState = assert_round_trip(&json!({
        "seed": 3_000_000_000_u32,
        "season": 2,
        "yearChoice": "random",
        "history": [
            { "season": 1, "year": null, "bedId": "bed-a", "cropId": "tomato", "harvested": true },
            { "season": 2, "year": 2019, "bedId": "bed-c", "cropId": "bean", "harvested": false },
        ],
        "reports": [typical, without, with],
        "trials": [{
            "ruleId": "basil-improves-tomato-flavor",
            "seasons": 2,
            "bedSeasons": 3,
            "totalRealized": 1.9,
        }],
        "revealed": ["carrots-love-tomatoes"],
    }));
    assert_eq!(state.seed, 3_000_000_000);
    assert_eq!(state.year_choice, YearChoice::Random);
    assert_eq!(state.reports[0].year.year, None);
}

#[test]
fn each_price_and_payback_shape_reads_as_its_own_variant_and_writes_back_unchanged() {
    let benchmark = benchmark_economy();
    let typed = typed_economy();

    let retail: PriceInUse = assert_round_trip(&benchmark["price"]);
    assert!(
        matches!(&retail, PriceInUse::Retail(price) if price.year == 2024 && price.state_code == "NJ")
    );
    let tariff: PriceInUse = assert_round_trip(&typed["price"]);
    assert!(matches!(tariff, PriceInUse::Typed(price) if price.currency == "EUR"));

    let band: PaybackYears = assert_round_trip(&benchmark["paybackYears"]);
    assert!(matches!(
        band,
        PaybackYears::Benchmark(Cited::Derived { .. })
    ));
    let point: PaybackYears = assert_round_trip(&typed["paybackYears"]);
    assert!(matches!(point, PaybackYears::Typed(payback) if payback.years == 4.838709677419355));

    // both whole economies, and one with neither a price nor a payback, as outside the EIA's
    // coverage with nothing typed
    assert_round_trip::<SeasonEconomy>(&benchmark);
    let economy: SeasonEconomy = assert_round_trip(&typed);
    assert!(economy.installed_cost.is_some());
    let mut unpriced = benchmark.clone();
    unpriced["electricityValue"] = Value::Null;
    unpriced["price"] = Value::Null;
    unpriced["paybackYears"] = Value::Null;
    let economy: SeasonEconomy = assert_round_trip(&unpriced);
    assert_eq!((economy.price, economy.payback_years), (None, None));

    // what the grower typed, and the inputs nobody has touched
    assert_round_trip::<EconomyInputs>(
        &json!({ "perKwh": 0.31, "currency": "EUR", "installedCost": 9000 }),
    );
    assert_round_trip::<EconomyInputs>(
        &json!({ "perKwh": null, "currency": "USD", "installedCost": null }),
    );

    // a source other than the grower is refused, and so is an object of neither shape
    let eia = json!({ "sourceId": "eia", "perKwh": 0.2, "currency": "USD" });
    assert!(serde_json::from_value::<PriceInUse>(eia).is_err());
    assert!(serde_json::from_value::<PaybackYears>(json!({ "years": 4 })).is_err());
}

#[test]
fn every_year_choice_and_outcome_kind_is_spelled_as_the_typescript_spells_it() {
    for choice in [
        "typical", "driest", "wettest", "hottest", "coolest", "random",
    ] {
        assert_round_trip::<YearChoice>(&json!(choice));
    }
    for kind in [
        "refused",
        "climate",
        "soil",
        "frosted",
        "unripe",
        "too-dark",
        "unlit",
        "harvested",
    ] {
        assert_round_trip::<OutcomeKind>(&json!(kind));
    }
}
