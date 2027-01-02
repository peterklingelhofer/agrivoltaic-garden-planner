//! The tables the coarse calls read, installed once, and the two coarse calls.
//!
//! The catalog, the companion and rotation rules with their functional groups, and the native
//! ranges never change within a session, and the catalog alone runs to 1.5 MB of JSON. So the
//! browser sends them once, through `install_static`, and they're held here behind a lock. A
//! coarse call, `plan_bed` or `simulate_season`, then carries only what changes from one call to
//! the next, and names crops by id. A coarse call made before the install is refused. The game
//! links this crate and calls the functions directly, so the install exists for the browser alone
//!
//! The fine calls (`fine`) answer one function of the ranking's stages, the plan, the wildlife match
//! or the companion scope for the TypeScript that still calls it piece by piece: the design search,
//! the pair engine, the planting and the crop calendar. A crop crosses by id where the browser
//! holds the installed catalog's own record, and whole where it doesn't, as a test's variant of a
//! shipped crop, so either way the answer is the function's for the crop the caller holds

use std::collections::{BTreeMap, HashMap};
use std::sync::{PoisonError, RwLock};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{answer, err, write, Envelope};
use crate::recommend::{
    self, default_weights, AutoRecommendInput, BedPlan, NativeRanges, PipelineInput, ScoreWeights,
    WildlifePreference,
};
use crate::simulation::{self, SeasonInput, SeasonResult, SeasonYear};
use crate::stages::{self, InteractionContext};
use crate::types::{
    partition_companion_rules, Bed, BedLight, CompanionRule, Crop, EconomyInputs,
    ExceedancePercentile, FunctionalGroups, GardenPlot, PartitionedCompanionRules, PlantingScale,
    PvArray, RecommendationSet, RetailPrice, RotationConstraint, SeasonRecord, Site,
};

/// The answer to a coarse call made before the tables are installed
const NOT_INSTALLED: &str = "install_static first";

/// What `install_static` parses once and every coarse call reads
struct Statics {
    crops: Vec<Crop>,
    rules: Vec<CompanionRule>,
    /// The same rules split by grade, each list in the order the rules came, as the season reads
    /// them
    partitioned: PartitionedCompanionRules,
    rotation: Vec<RotationConstraint>,
    functional_groups: FunctionalGroups,
    native_ranges: NativeRanges,
    /// Each crop's place in `crops` by id, the first where two share one, as a search would find
    crop_index: HashMap<String, usize>,
}

impl Statics {
    fn crop(&self, id: &str) -> Result<&Crop, String> {
        self.crop_index
            .get(id)
            .and_then(|&index| self.crops.get(index))
            .ok_or_else(|| format!("no crop `{id}` in the installed catalog"))
    }
}

/// Empty until the first install, and replaced whole by each later one
static INSTALLED: RwLock<Option<Statics>> = RwLock::new(None);

/// `install_static`'s input: the app's own catalog, rules, rotation constraints, the functional
/// groups the rules resolve through, and the native ranges, where `null` and `[]` stay two answers
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InstallRequest {
    crops: Vec<Crop>,
    rules: Vec<CompanionRule>,
    rotation: Vec<RotationConstraint>,
    functional_groups: FunctionalGroups,
    native_ranges: NativeRanges,
}

/// What an install holds, counted, so the caller can see the tables arrived whole
#[derive(Serialize)]
struct Installed {
    crops: usize,
    rules: usize,
    rotation: usize,
}

/// `plan_bed`'s input: the TypeScript's `AutoRecommendInput` without what the install holds, and
/// the one bed's light, which the caller has dimmed by the surroundings as the TypeScript's callers
/// do. A `null` or missing option reads as the TypeScript's absent one: the 20 percent frost level,
/// the default weights and no wildlife preference. An empty `preferredCropIds` names no crop
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanBedRequest {
    site: Site,
    plot: GardenPlot,
    light: BedLight,
    frost_percentile: Option<ExceedancePercentile>,
    weights: Option<ScoreWeights>,
    preferred_crop_ids: Vec<String>,
    wildlife: Option<WildlifePreference>,
}

/// `simulate_season`'s input: the TypeScript's `SeasonInput` without what the install holds. The
/// year's weather crosses as `WeatherYear`
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SeasonRequest {
    site: Site,
    year: SeasonYear,
    plot: GardenPlot,
    bed_light: Vec<BedLight>,
    history: Vec<SeasonRecord>,
    season: u32,
    seed: u32,
    frost_percentile: ExceedancePercentile,
    retail_price: Option<RetailPrice>,
    economy_inputs: EconomyInputs,
}

/// `install_static`: parses the tables and puts them in place of any installed before. A refused
/// input leaves the installed tables as they were
pub(super) fn install_static(name: &str, input: &str) -> String {
    install_into(&INSTALLED, name, input)
}

/// `plan_bed`: one bed's ranking beside its calendar, through `recommend::plan_bed`
pub(super) fn plan_bed(name: &str, input: &str) -> String {
    with_installed(&INSTALLED, name, input, plan_bed_with)
}

/// `simulate_season`: one season of the garden, through `simulation::simulate_season`
pub(super) fn simulate_season(name: &str, input: &str) -> String {
    with_installed(&INSTALLED, name, input, simulate_season_with)
}

fn install_into(lock: &RwLock<Option<Statics>>, name: &str, input: &str) -> String {
    answer(name, input, |request: InstallRequest| {
        let installed = Installed {
            crops: request.crops.len(),
            rules: request.rules.len(),
            rotation: request.rotation.len(),
        };
        let mut crop_index = HashMap::new();
        for (index, crop) in request.crops.iter().enumerate() {
            crop_index.entry(crop.id.clone()).or_insert(index);
        }
        let statics = Statics {
            partitioned: partition_companion_rules(&request.rules),
            crop_index,
            crops: request.crops,
            rules: request.rules,
            rotation: request.rotation,
            functional_groups: request.functional_groups,
            native_ranges: request.native_ranges,
        };
        // the value is replaced in one assignment, so a lock poisoned by a panicking reader still
        // holds a whole set of tables, and the next install may take it
        *lock.write().unwrap_or_else(PoisonError::into_inner) = Some(statics);
        installed
    })
}

/// Runs a coarse call against the installed tables, or refuses before reading the input when
/// there are none
fn with_installed<I, O>(
    lock: &RwLock<Option<Statics>>,
    name: &str,
    input: &str,
    run: impl FnOnce(&Statics, I) -> O,
) -> String
where
    I: DeserializeOwned,
    O: Serialize,
{
    let guard = lock.read().unwrap_or_else(PoisonError::into_inner);
    match guard.as_ref() {
        Some(statics) => answer(name, input, |request| run(statics, request)),
        None => err(NOT_INSTALLED),
    }
}

fn plan_bed_with(statics: &Statics, request: PlanBedRequest) -> BedPlan {
    let PlanBedRequest {
        site,
        plot,
        light,
        frost_percentile,
        weights,
        preferred_crop_ids,
        wildlife,
    } = request;
    let input = AutoRecommendInput {
        site: &site,
        plot: &plot,
        bed_light: std::slice::from_ref(&light),
        catalog: &statics.crops,
        companion_rules: &statics.rules,
        rotation_constraints: &statics.rotation,
        functional_groups: &statics.functional_groups,
        frost_percentile,
        weights,
        preferred_crop_ids: &preferred_crop_ids,
        wildlife,
        native_ranges: &statics.native_ranges,
    };
    recommend::plan_bed(&input, &light)
}

fn simulate_season_with(statics: &Statics, request: SeasonRequest) -> SeasonResult {
    simulation::simulate_season(&SeasonInput {
        site: &request.site,
        year: &request.year,
        plot: &request.plot,
        bed_light: &request.bed_light,
        catalog: &statics.crops,
        rules: &statics.partitioned,
        rotation: &statics.rotation,
        history: &request.history,
        season: request.season,
        seed: request.seed,
        frost_percentile: request.frost_percentile,
        retail_price: request.retail_price.as_ref(),
        economy_inputs: &request.economy_inputs,
        functional_groups: &statics.functional_groups,
    })
}

/// A crop as a fine call names it: `{ "id": ... }`, read from the installed catalog, or
/// `{ "whole": ... }`, for a crop the browser holds in another form than the installed record, as a
/// test's variant of a shipped crop is. Tagged by its one key rather than untagged, because an
/// untagged crop buffers the input and builds a second reader for the whole `Crop` type, which
/// cost the wasm 117 kB when it was tried
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum CropRef {
    Id(String),
    Whole(Box<Crop>),
}

impl CropRef {
    fn resolve<'a>(&'a self, statics: &'a Statics) -> Result<&'a Crop, String> {
        match self {
            Self::Id(id) => statics.crop(id),
            Self::Whole(crop) => Ok(crop),
        }
    }
}

/// A companion rule as `rule_effect` and `rules_apply` name it, on the terms `CropRef` keeps
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RuleRef {
    Id(String),
    Whole(Box<CompanionRule>),
}

impl RuleRef {
    fn resolve<'a>(&'a self, statics: &'a Statics) -> Result<&'a CompanionRule, String> {
        match self {
            Self::Id(id) => statics
                .rules
                .iter()
                .find(|rule| rule.core().id() == id)
                .ok_or_else(|| format!("no rule `{id}` among the installed rules")),
            Self::Whole(rule) => Ok(rule),
        }
    }
}

/// `run_recommendation_pipeline`'s input: the TypeScript's `PipelineInput` without what the
/// install holds. Missing weights read as the default ones
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PipelineRequest {
    site: Site,
    plot: GardenPlot,
    bed_light: Vec<BedLight>,
    frost_percentile: ExceedancePercentile,
    weights: Option<ScoreWeights>,
    preferred_crop_ids: Vec<String>,
    wildlife: Option<WildlifePreference>,
}

/// `auto_recommend`'s input: `plan_bed`'s for every bed at once
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AutoRequest {
    site: Site,
    plot: GardenPlot,
    bed_light: Vec<BedLight>,
    frost_percentile: Option<ExceedancePercentile>,
    weights: Option<ScoreWeights>,
    preferred_crop_ids: Vec<String>,
    wildlife: Option<WildlifePreference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CropRequest {
    crop: CropRef,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CropClimateRequest {
    crop: CropRef,
    site: Site,
    frost_percentile: ExceedancePercentile,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CropLightRequest {
    crop: CropRef,
    light: BedLight,
    site: Site,
    frost_percentile: ExceedancePercentile,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LightForCropRequest {
    crop: CropRef,
    light: BedLight,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CropBedRequest {
    crop: CropRef,
    bed: Bed,
    site: Site,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CanopyTierRequest {
    crop: CropRef,
    arrays: Vec<PvArray>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MatureWidthRequest {
    crop: CropRef,
    target_year: f64,
}

/// A missing preference reads as no preference, which answers `None` for every crop
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WildlifeRequest {
    crop: CropRef,
    preference: Option<WildlifePreference>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleRequest {
    rule: RuleRef,
}

/// One candidate and the crops beside it, the two parts of an `InteractionContext` a rule's scope
/// reads beyond the climate and the scale
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyContext {
    candidate: CropRef,
    selected: Vec<CropRef>,
}

/// Every rule against every context in one crossing, for the pair engine, which asks both ways
/// round of each pair of crops it weighs
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RulesApplyRequest {
    rules: Vec<RuleRef>,
    contexts: Vec<ApplyContext>,
    koppen_code: String,
    scale: PlantingScale,
}

/// The fine calls, each one function of this crate read against the installed tables. Every name
/// `json::call` doesn't answer itself arrives here, so an unknown name is refused here, before the
/// tables are looked at
pub(super) fn fine(name: &str, input: &str) -> String {
    match name {
        "run_recommendation_pipeline" => with_installed(&INSTALLED, name, input, pipeline_with),
        "auto_recommend" => with_installed(&INSTALLED, name, input, auto_recommend_with),
        "climate_gate" => checked(name, input, |statics, request: CropClimateRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::climate_gate(
                crop,
                &request.site,
                request.frost_percentile,
            ))
        }),
        "photoperiod_gate" => checked(name, input, |statics, request: CropClimateRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::photoperiod_gate(
                crop,
                &request.site,
                request.frost_percentile,
            ))
        }),
        "season_gdd_available" => checked(name, input, |statics, request: CropClimateRequest| {
            Ok(stages::season_gdd_available(
                request.crop.resolve(statics)?,
                &request.site,
                request.frost_percentile,
            ))
        }),
        "light_gate" => checked(name, input, |statics, request: CropLightRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::light_gate(
                crop,
                &request.light,
                &request.site,
                request.frost_percentile,
            ))
        }),
        "season_light_for" => checked(name, input, |statics, request: CropLightRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::season_light_for(
                crop,
                &request.light,
                &request.site,
                request.frost_percentile,
            ))
        }),
        "light_for_crop" => checked(name, input, |statics, request: LightForCropRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::light_for_crop(&request.light, crop).into_owned())
        }),
        "soil_water_stage" => checked(name, input, |statics, request: CropBedRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::soil_water_stage(crop, &request.bed, &request.site))
        }),
        "drought_penalty_for" => checked(name, input, |statics, request: CropBedRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::drought_penalty_for(
                crop,
                &request.bed,
                &request.site,
            ))
        }),
        "hard_ph_envelope" => checked(name, input, |statics, request: CropRequest| {
            Ok(stages::hard_ph_envelope(request.crop.resolve(statics)?))
        }),
        "assign_canopy_tier" => checked(name, input, |statics, request: CanopyTierRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::assign_canopy_tier(crop, &request.arrays))
        }),
        "mature_width_at" => checked(name, input, |statics, request: MatureWidthRequest| {
            let crop = request.crop.resolve(statics)?;
            Ok(stages::mature_width_at(crop, request.target_year))
        }),
        "wildlife_match" => checked(name, input, |statics, request: WildlifeRequest| {
            let crop = request.crop.resolve(statics)?;
            let preference = request
                .preference
                .unwrap_or_else(recommend::no_wildlife_preference);
            Ok(recommend::wildlife_match(
                crop,
                &preference,
                &statics.native_ranges,
            ))
        }),
        "rule_effect" => checked(name, input, |statics, request: RuleRequest| {
            match request.rule.resolve(statics)? {
                CompanionRule::Scorable(rule) => Ok(stages::rule_effect(rule)),
                _ => Err("only a rule graded A or B has an effect to score".to_owned()),
            }
        }),
        "rules_apply" => checked(name, input, rules_apply_with),
        _ => err(&format!("unknown call `{name}`")),
    }
}

/// `with_installed` for a call whose answer can be refused after the input reads, as a crop the
/// installed catalog lacks is
fn checked<I, O>(
    name: &str,
    input: &str,
    run: impl FnOnce(&Statics, I) -> Result<O, String>,
) -> String
where
    I: DeserializeOwned,
    O: Serialize,
{
    let guard = INSTALLED.read().unwrap_or_else(PoisonError::into_inner);
    let Some(statics) = guard.as_ref() else {
        return err(NOT_INSTALLED);
    };
    match serde_json::from_str::<I>(input) {
        Ok(request) => match run(statics, request) {
            Ok(value) => write(&Envelope::Ok(&value)),
            Err(message) => err(&format!("{name}: {message}")),
        },
        Err(error) => err(&format!("{name}: {error}")),
    }
}

fn pipeline_with(statics: &Statics, request: PipelineRequest) -> Vec<RecommendationSet> {
    recommend::run_recommendation_pipeline(&PipelineInput {
        site: &request.site,
        plot: &request.plot,
        bed_light: &request.bed_light,
        catalog: &statics.crops,
        companion_rules: &statics.rules,
        rotation_constraints: &statics.rotation,
        functional_groups: &statics.functional_groups,
        frost_percentile: request.frost_percentile,
        weights: request.weights.unwrap_or(default_weights()),
        preferred_crop_ids: &request.preferred_crop_ids,
        wildlife: request.wildlife,
        native_ranges: &statics.native_ranges,
    })
}

fn auto_recommend_with(statics: &Statics, request: AutoRequest) -> recommend::GardenPlan {
    recommend::auto_recommend(&AutoRecommendInput {
        site: &request.site,
        plot: &request.plot,
        bed_light: &request.bed_light,
        catalog: &statics.crops,
        companion_rules: &statics.rules,
        rotation_constraints: &statics.rotation,
        functional_groups: &statics.functional_groups,
        frost_percentile: request.frost_percentile,
        weights: request.weights,
        preferred_crop_ids: &request.preferred_crop_ids,
        wildlife: request.wildlife,
        native_ranges: &statics.native_ranges,
    })
}

/// Each context's answer for each rule, in the order both came. A scope reads neither the history
/// nor a family lookup, so the context carries an empty history and a lookup that finds nothing,
/// as the pair engine's own context does
fn rules_apply_with(
    statics: &Statics,
    request: RulesApplyRequest,
) -> Result<Vec<Vec<bool>>, String> {
    let rules = request
        .rules
        .iter()
        .map(|rule| rule.resolve(statics))
        .collect::<Result<Vec<_>, _>>()?;
    let history = BTreeMap::new();
    let no_family = |_: &str| None;
    request
        .contexts
        .iter()
        .map(|context| {
            let candidate = context.candidate.resolve(statics)?;
            let selected = context
                .selected
                .iter()
                .map(|crop| crop.resolve(statics))
                .collect::<Result<Vec<_>, _>>()?;
            let scope = InteractionContext {
                candidate,
                selected: &selected,
                history_by_year: &history,
                family_of: &no_family,
                koppen_code: &request.koppen_code,
                scale: request.scale,
                functional_groups: &statics.functional_groups,
            };
            Ok(rules
                .iter()
                .map(|rule| stages::rule_applies_in_context(rule.core(), &scope))
                .collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::json::call;
    use crate::json::tests::{err_of, ok_of};
    use crate::recommend::{default_weights, no_wildlife_preference};
    use crate::simulation::{default_economy_inputs, typical_year};
    use crate::types::{BedLightAtHeight, ResolvedCompanions, WeatherSourceId, WeatherYear};

    type Checked = Result<(), serde_json::Error>;

    const CATALOG: &str = include_str!("../../../../data/crops.resolved.json");
    const COMPANIONS: &str = include_str!("../../../../data/companions.resolved.json");
    const NATIVE_RANGES: &str = include_str!("../../../../data/native-ranges.resolved.json");
    const SITE: &str = include_str!("../../tests/fixtures/site.json");
    const PLOT: &str = include_str!("../../tests/fixtures/plot.json");
    const BED_LIGHT: &str = include_str!("../../tests/fixtures/bed-light.json");

    /// The install the browser sends, built from the three resolved documents the app's own
    /// modules write
    fn install_request() -> Result<Value, serde_json::Error> {
        let catalog: Value = serde_json::from_str(CATALOG)?;
        let companions: Value = serde_json::from_str(COMPANIONS)?;
        let native: Value = serde_json::from_str(NATIVE_RANGES)?;
        Ok(json!({
            "crops": catalog["crops"],
            "rules": companions["rules"],
            "rotation": companions["rotation"],
            "functionalGroups": companions["functionalGroups"],
            "nativeRanges": native["ranges"],
        }))
    }

    fn installed_lock() -> Result<RwLock<Option<Statics>>, serde_json::Error> {
        let lock = RwLock::new(None);
        ok_of(&install_into(
            &lock,
            "install_static",
            &install_request()?.to_string(),
        ))?;
        Ok(lock)
    }

    fn light_for(bed_id: &str) -> Result<BedLight, serde_json::Error> {
        let mut light: BedLight = serde_json::from_str(BED_LIGHT)?;
        light.bed_id = bed_id.to_owned();
        Ok(light)
    }

    /// Two weeks of the testkit's synthetic hours from 1 January 2021, enough for the energy
    /// report a season runs
    fn weather_year() -> WeatherYear {
        let hours = 24 * 14;
        let column = |base: f32, swing: f32| -> Vec<f32> {
            (0..hours)
                .map(|hour| f32::max(0.0, base - swing * ((hour % 24) as f32 - 12.0).abs()))
                .collect()
        };
        WeatherYear {
            source: WeatherSourceId::OpenMeteo,
            utc_offset_hours: -5.0,
            irradiance_offset_ms: 0.0,
            closure_component: Default::default(),
            utc_millis: (0..hours)
                .map(|hour| 1_609_459_200_000.0 + hour as f64 * 3_600_000.0)
                .collect(),
            ghi_w_m2: column(700.0, 90.0),
            dni_w_m2: vec![0.0; hours],
            dhi_w_m2: vec![0.0; hours],
            dry_bulb_c: column(14.0, 0.5),
            dew_point_c: vec![8.0; hours],
            wind_speed_m_s: vec![2.0; hours],
            pressure_mb: vec![1013.25; hours],
            precip_mm: None,
            offset_minutes: vec![-300; hours],
        }
    }

    #[test]
    fn a_coarse_call_before_the_install_is_refused() -> Checked {
        let empty = RwLock::new(None);
        for (name, run) in [
            (
                "plan_bed",
                with_installed(&empty, "plan_bed", "{}", plan_bed_with),
            ),
            (
                "simulate_season",
                with_installed(&empty, "simulate_season", "{}", simulate_season_with),
            ),
        ] {
            assert_eq!(err_of(&run)?, NOT_INSTALLED, "{name}");
        }
        Ok(())
    }

    /// The counts of what arrived, the null and the empty native range kept apart, and a second
    /// install in place of the first
    #[test]
    fn an_install_holds_the_tables_and_a_second_replaces_the_first() -> Checked {
        let lock = RwLock::new(None);
        let request = install_request()?;
        assert_eq!(
            ok_of(&install_into(&lock, "install_static", &request.to_string()))?,
            json!({ "crops": 264, "rules": 31, "rotation": 3 })
        );
        {
            let guard = lock.read().unwrap_or_else(PoisonError::into_inner);
            let statics = guard.as_ref().map(|statics| &statics.native_ranges);
            assert_eq!(
                statics.and_then(|ranges| ranges.get("blackberry")),
                Some(&None)
            );
            assert_eq!(
                statics.and_then(|ranges| ranges.get("lemon")),
                Some(&Some(Vec::new()))
            );
        }
        let mut smaller = request;
        smaller["crops"] = json!(smaller["crops"].as_array().map(|crops| &crops[..10]));
        smaller["rules"] = json!([]);
        assert_eq!(
            ok_of(&install_into(&lock, "install_static", &smaller.to_string()))?,
            json!({ "crops": 10, "rules": 0, "rotation": 3 })
        );
        let request = json!({
            "site": serde_json::from_str::<Value>(SITE)?,
            "plot": serde_json::from_str::<Value>(PLOT)?,
            "light": light_for("bed-1")?,
            "preferredCropIds": [],
        });
        let plan = ok_of(&with_installed(
            &lock,
            "plan_bed",
            &request.to_string(),
            plan_bed_with,
        ))?;
        assert_eq!(plan["ranked"].as_array().map(Vec::len), Some(10));
        Ok(())
    }

    #[test]
    fn a_refused_install_keeps_the_tables_installed_before() -> Checked {
        let lock = installed_lock()?;
        let refused = err_of(&install_into(&lock, "install_static", r#"{"crops":[]}"#))?;
        assert!(refused.starts_with("install_static: "), "{refused}");
        let guard = lock.read().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(guard.as_ref().map(|statics| statics.crops.len()), Some(264));
        Ok(())
    }

    /// Every option given and every option left out, each answered with what `plan_bed` itself
    /// returns over the same tables
    #[test]
    fn plan_bed_answers_what_the_pipeline_answers() -> Checked {
        let lock = installed_lock()?;
        let site: Site = serde_json::from_str(SITE)?;
        let plot: GardenPlot = serde_json::from_str(PLOT)?;
        let catalog: Value = serde_json::from_str(CATALOG)?;
        let crops: Vec<Crop> = serde_json::from_value(catalog["crops"].clone())?;
        let companions: ResolvedCompanions = serde_json::from_str(COMPANIONS)?;
        let native: recommend::ResolvedNativeRanges = serde_json::from_str(NATIVE_RANGES)?;
        let preferred = vec!["ramps".to_owned(), "kale".to_owned()];
        let wildlife = WildlifePreference {
            favor_native: true,
            favor_pollinators: true,
            botanical_area: Some("MAS".to_owned()),
        };
        for bed in &plot.beds {
            let light = light_for(&bed.id)?;
            for given in [false, true] {
                let input = AutoRecommendInput {
                    site: &site,
                    plot: &plot,
                    bed_light: std::slice::from_ref(&light),
                    catalog: &crops,
                    companion_rules: &companions.rules,
                    rotation_constraints: &companions.rotation,
                    functional_groups: &companions.functional_groups,
                    frost_percentile: given.then_some(ExceedancePercentile::P50),
                    weights: given.then(default_weights),
                    preferred_crop_ids: if given { preferred.as_slice() } else { &[] },
                    wildlife: given.then(|| wildlife.clone()),
                    native_ranges: &native.ranges,
                };
                let request = json!({
                    "site": site,
                    "plot": plot,
                    "light": light,
                    "frostPercentile": input.frost_percentile,
                    "weights": input.weights,
                    "preferredCropIds": input.preferred_crop_ids,
                    "wildlife": input.wildlife,
                });
                assert_eq!(
                    ok_of(&with_installed(
                        &lock,
                        "plan_bed",
                        &request.to_string(),
                        plan_bed_with
                    ))?,
                    serde_json::to_value(recommend::plan_bed(&input, &light))?,
                    "{} with the options {}",
                    bed.id,
                    if given { "given" } else { "left out" }
                );
            }
        }
        Ok(())
    }

    #[test]
    fn simulate_season_answers_what_the_season_answers() -> Checked {
        let lock = installed_lock()?;
        let site: Site = serde_json::from_str(SITE)?;
        let plot: GardenPlot = serde_json::from_str(PLOT)?;
        let catalog: Value = serde_json::from_str(CATALOG)?;
        let crops: Vec<Crop> = serde_json::from_value(catalog["crops"].clone())?;
        let companions: ResolvedCompanions = serde_json::from_str(COMPANIONS)?;
        let year = typical_year(&site, &weather_year());
        let bed_light = plot
            .beds
            .iter()
            .map(|bed| light_for(&bed.id))
            .collect::<Result<Vec<_>, _>>()?;
        let economy_inputs = default_economy_inputs();
        let rules = partition_companion_rules(&companions.rules);
        let mut history: Vec<SeasonRecord> = Vec::new();
        for season in 1..=2 {
            let expected = simulation::simulate_season(&SeasonInput {
                site: &site,
                year: &year,
                plot: &plot,
                bed_light: &bed_light,
                catalog: &crops,
                rules: &rules,
                rotation: &companions.rotation,
                history: &history,
                season,
                seed: 1,
                frost_percentile: ExceedancePercentile::P50,
                retail_price: None,
                economy_inputs: &economy_inputs,
                functional_groups: &companions.functional_groups,
            });
            let request = json!({
                "site": site,
                "year": year,
                "plot": plot,
                "bedLight": bed_light,
                "history": history,
                "season": season,
                "seed": 1,
                "frostPercentile": 50,
                "retailPrice": null,
                "economyInputs": economy_inputs,
            });
            assert_eq!(
                ok_of(&with_installed(
                    &lock,
                    "simulate_season",
                    &request.to_string(),
                    simulate_season_with
                ))?,
                serde_json::to_value(&expected)?,
                "season {season}"
            );
            history.extend(expected.records);
        }
        Ok(())
    }

    #[test]
    fn each_coarse_refusal_names_its_problem() -> Checked {
        let lock = installed_lock()?;
        let mut request = json!({
            "site": serde_json::from_str::<Value>(SITE)?,
            "plot": serde_json::from_str::<Value>(PLOT)?,
            "light": light_for("bed-1")?,
            "preferredCropIds": [],
            "wildlife": no_wildlife_preference(),
        });
        let plan = |request: &Value| {
            err_of(&with_installed(
                &lock,
                "plan_bed",
                &request.to_string(),
                plan_bed_with,
            ))
        };
        request["catalog"] = json!([]);
        let extra = plan(&request)?;
        assert!(
            extra.starts_with("plan_bed: unknown field `catalog`"),
            "{extra}"
        );
        if let Some(fields) = request.as_object_mut() {
            fields.remove("catalog");
            fields.remove("light");
        }
        let missing = plan(&request)?;
        assert!(missing.contains("missing field `light`"), "{missing}");
        let season = err_of(&with_installed(
            &lock,
            "simulate_season",
            r#"{"season":-1}"#,
            simulate_season_with,
        ))?;
        assert!(season.starts_with("simulate_season: "), "{season}");
        Ok(())
    }

    /// Every fine call through the dispatcher and the shared tables, each answered with what its
    /// function returns over the same tables, for a crop named by id and the same crop sent whole
    #[test]
    fn each_fine_call_answers_what_its_function_returns() -> Checked {
        ok_of(&call("install_static", &install_request()?.to_string()))?;
        let site: Site = serde_json::from_str(SITE)?;
        let plot: GardenPlot = serde_json::from_str(PLOT)?;
        let catalog: Value = serde_json::from_str(CATALOG)?;
        let crops: Vec<Crop> = serde_json::from_value(catalog["crops"].clone())?;
        let companions: ResolvedCompanions = serde_json::from_str(COMPANIONS)?;
        let native: recommend::ResolvedNativeRanges = serde_json::from_str(NATIVE_RANGES)?;
        let light = light_for("bed-1")?;
        // two planes above the ground, for the one call that reads between them
        let mut planed = light.clone();
        planed.at_heights = [0.5, 2.0]
            .map(|height_m| BedLightAtHeight {
                height_m,
                monthly_mean_dli_mol_m2_day: light
                    .monthly_mean_dli_mol_m2_day
                    .map(|value| value * (1.0 + height_m)),
                monthly_baked_mean_dli_mol_m2_day: light.monthly_baked_mean_dli_mol_m2_day,
            })
            .into();
        let mut bed = plot.beds[0].clone();
        bed.irrigation.available = false;
        let p50 = ExceedancePercentile::P50;
        let preference = WildlifePreference {
            favor_native: true,
            favor_pollinators: true,
            botanical_area: Some("MAS".to_owned()),
        };
        let fine = |name: &str, request: Value| ok_of(&call(name, &request.to_string()));
        for id in ["tomato", "ramps", "blueberry", "soybean"] {
            let Some(crop) = crops.iter().find(|crop| crop.id == id) else {
                panic!("{id} is in the catalog");
            };
            let season = stages::season_light_for(crop, &light, &site, p50);
            for named in [json!({ "id": id }), json!({ "whole": crop })] {
                let with = |fields: Value| {
                    let mut request = fields;
                    request["crop"] = named.clone();
                    request
                };
                assert_eq!(
                    fine(
                        "climate_gate",
                        with(json!({ "site": site, "frostPercentile": 50 }))
                    )?,
                    serde_json::to_value(stages::climate_gate(crop, &site, p50))?,
                    "{id}"
                );
                assert_eq!(
                    fine(
                        "photoperiod_gate",
                        with(json!({ "site": site, "frostPercentile": 50 }))
                    )?,
                    serde_json::to_value(stages::photoperiod_gate(crop, &site, p50))?,
                    "{id}"
                );
                assert_eq!(
                    fine(
                        "season_gdd_available",
                        with(json!({ "site": site, "frostPercentile": 50 }))
                    )?,
                    json!(stages::season_gdd_available(crop, &site, p50)),
                    "{id}"
                );
                let lit = json!({ "light": light, "site": site, "frostPercentile": 50 });
                assert_eq!(
                    fine("light_gate", with(lit.clone()))?,
                    serde_json::to_value(stages::light_gate(crop, &light, &site, p50))?,
                    "{id}"
                );
                assert_eq!(
                    fine("season_light_for", with(lit))?,
                    serde_json::to_value(&season)?,
                    "{id}"
                );
                assert_eq!(
                    fine("light_for_crop", with(json!({ "light": planed })))?,
                    serde_json::to_value(stages::light_for_crop(&planed, crop))?,
                    "{id}"
                );
                let in_bed = json!({ "bed": bed, "site": site });
                assert_eq!(
                    fine("soil_water_stage", with(in_bed.clone()))?,
                    serde_json::to_value(stages::soil_water_stage(crop, &bed, &site))?,
                    "{id}"
                );
                assert_eq!(
                    fine("drought_penalty_for", with(in_bed))?,
                    json!(stages::drought_penalty_for(crop, &bed, &site)),
                    "{id}"
                );
                assert_eq!(
                    fine("hard_ph_envelope", with(json!({})))?,
                    json!(stages::hard_ph_envelope(crop)),
                    "{id}"
                );
                assert_eq!(
                    fine("assign_canopy_tier", with(json!({ "arrays": plot.arrays })))?,
                    serde_json::to_value(stages::assign_canopy_tier(crop, &plot.arrays))?,
                    "{id}"
                );
                assert_eq!(
                    fine("mature_width_at", with(json!({ "targetYear": 5 })))?,
                    json!(stages::mature_width_at(crop, 5.0)),
                    "{id}"
                );
                for asked in [Some(preference.clone()), None] {
                    let held = asked
                        .clone()
                        .unwrap_or_else(recommend::no_wildlife_preference);
                    assert_eq!(
                        fine("wildlife_match", with(json!({ "preference": asked })))?,
                        json!(recommend::wildlife_match(crop, &held, &native.ranges)),
                        "{id}"
                    );
                }
            }
        }

        for rule in &companions.rules {
            let effect = match rule {
                CompanionRule::Scorable(scorable) => Some(stages::rule_effect(scorable)),
                _ => None,
            };
            let request = json!({ "rule": { "id": rule.core().id() } });
            let answer = call("rule_effect", &request.to_string());
            match effect {
                Some(effect) => assert_eq!(ok_of(&answer)?, serde_json::to_value(effect)?),
                None => assert!(err_of(&answer)?.starts_with("rule_effect: only a rule graded")),
            }
        }

        let preferred = vec!["ramps".to_owned()];
        let pipeline = PipelineInput {
            site: &site,
            plot: &plot,
            bed_light: std::slice::from_ref(&light),
            catalog: &crops,
            companion_rules: &companions.rules,
            rotation_constraints: &companions.rotation,
            functional_groups: &companions.functional_groups,
            frost_percentile: p50,
            weights: default_weights(),
            preferred_crop_ids: &preferred,
            wildlife: Some(preference.clone()),
            native_ranges: &native.ranges,
        };
        assert_eq!(
            fine(
                "run_recommendation_pipeline",
                json!({
                    "site": site,
                    "plot": plot,
                    "bedLight": [light],
                    "frostPercentile": 50,
                    "weights": null,
                    "preferredCropIds": preferred,
                    "wildlife": preference,
                })
            )?,
            serde_json::to_value(recommend::run_recommendation_pipeline(&pipeline))?
        );
        let lights = plot
            .beds
            .iter()
            .map(|bed| light_for(&bed.id))
            .collect::<Result<Vec<_>, _>>()?;
        let auto = AutoRecommendInput {
            site: &site,
            plot: &plot,
            bed_light: &lights,
            catalog: &crops,
            companion_rules: &companions.rules,
            rotation_constraints: &companions.rotation,
            functional_groups: &companions.functional_groups,
            frost_percentile: None,
            weights: None,
            preferred_crop_ids: &[],
            wildlife: None,
            native_ranges: &native.ranges,
        };
        assert_eq!(
            fine(
                "auto_recommend",
                json!({ "site": site, "plot": plot, "bedLight": lights, "preferredCropIds": [] })
            )?,
            serde_json::to_value(recommend::auto_recommend(&auto))?
        );
        Ok(())
    }

    /// Both ways round of a pair the shipped rules join, every scorable rule by id, and one sent
    /// whole, each answered as the scope itself answers
    #[test]
    fn rules_apply_answers_the_scope_for_every_rule_and_context() -> Checked {
        ok_of(&call("install_static", &install_request()?.to_string()))?;
        let site: Site = serde_json::from_str(SITE)?;
        let catalog: Value = serde_json::from_str(CATALOG)?;
        let crops: Vec<Crop> = serde_json::from_value(catalog["crops"].clone())?;
        let companions: ResolvedCompanions = serde_json::from_str(COMPANIONS)?;
        let partitioned = partition_companion_rules(&companions.rules);
        let crop = |id: &str| crops.iter().find(|crop| crop.id == id);
        let (Some(corn), Some(bean)) = (crop("sweet-corn"), crop("bean-pole")) else {
            panic!("the three sisters are in the catalog");
        };
        let history = BTreeMap::new();
        let no_family = |_: &str| None;
        let scope = |candidate: &Crop, beside: &Crop| -> Vec<bool> {
            let selected = [beside];
            let context = InteractionContext {
                candidate,
                selected: &selected,
                history_by_year: &history,
                family_of: &no_family,
                koppen_code: &site.koppen_code,
                scale: PlantingScale::Bed,
                functional_groups: &companions.functional_groups,
            };
            partitioned
                .scorable
                .iter()
                .map(|rule| stages::rule_applies_in_context(rule, &context))
                .collect()
        };
        let expected = vec![scope(corn, bean), scope(bean, corn)];
        assert!(
            expected.iter().flatten().any(|&applies| applies),
            "some shipped rule joins corn and beans, so the answer isn't vacuous"
        );
        let mut rules: Vec<Value> = partitioned
            .scorable
            .iter()
            .map(|rule| json!({ "id": rule.id }))
            .collect();
        rules[0] = json!({ "whole": CompanionRule::Scorable(partitioned.scorable[0].clone()) });
        let answer = ok_of(&call(
            "rules_apply",
            &json!({
                "rules": rules,
                "contexts": [
                    { "candidate": { "id": "sweet-corn" }, "selected": [{ "id": "bean-pole" }] },
                    { "candidate": { "id": "bean-pole" }, "selected": [{ "whole": corn }] },
                ],
                "koppenCode": site.koppen_code,
                "scale": "bed",
            })
            .to_string(),
        ))?;
        assert_eq!(answer, json!(expected));
        Ok(())
    }

    #[test]
    fn a_fine_call_names_what_it_cant_find() -> Checked {
        ok_of(&call("install_static", &install_request()?.to_string()))?;
        let missing = err_of(&call(
            "hard_ph_envelope",
            r#"{"crop":{"id":"no-such-crop"}}"#,
        ))?;
        assert_eq!(
            missing,
            "hard_ph_envelope: no crop `no-such-crop` in the installed catalog"
        );
        let rule = err_of(&call(
            "rules_apply",
            r#"{"rules":[{"id":"no-such-rule"}],"contexts":[],"koppenCode":"Dfb","scale":"bed"}"#,
        ))?;
        assert_eq!(
            rule,
            "rules_apply: no rule `no-such-rule` among the installed rules"
        );
        let unknown = err_of(&call("no_such_call", "{}"))?;
        assert_eq!(unknown, "unknown call `no_such_call`");
        Ok(())
    }

    /// The three names through the dispatcher and the lock the browser's calls share. Every
    /// install a test makes there is of the same tables, so no test can see another's
    #[test]
    fn the_dispatcher_reaches_the_shared_tables() -> Checked {
        assert_eq!(
            ok_of(&call("install_static", &install_request()?.to_string()))?,
            json!({ "crops": 264, "rules": 31, "rotation": 3 })
        );
        let request = json!({
            "site": serde_json::from_str::<Value>(SITE)?,
            "plot": serde_json::from_str::<Value>(PLOT)?,
            "light": light_for("bed-2")?,
            "preferredCropIds": [],
        });
        let plan = ok_of(&call("plan_bed", &request.to_string()))?;
        assert_eq!(plan["bedId"], json!("bed-2"));
        assert_eq!(plan["ranked"].as_array().map(Vec::len), Some(264));
        Ok(())
    }
}
