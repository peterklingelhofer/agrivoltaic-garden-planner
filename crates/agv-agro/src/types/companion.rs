//! Companion and rotation rules, from `src/types/companion.ts` and the helpers of
//! `src/data/companions.ts`, read from `data/companions.resolved.json`.
//!
//! Decision Record 11 grades every companion claim A to E, and only A and B may score.
//! `docs/ARCHITECTURE.md` 3.4 makes that structural: a rule is one of three shapes its grade
//! decides, and every scoring signature takes the scorable shape alone, so a folklore rule can't
//! reach a score however it's passed. Each shape repeats the eleven shared fields as its own and
//! refuses a key it doesn't name, and `CompanionRule` reads whichever of the three an object is

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::band::Banded;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InteractionKind {
    HostFindingDisruption,
    TrapCrop,
    RepellentVolatile,
    NaturalEnemyProvision,
    PollinatorProvision,
    NitrogenFixationTransfer,
    NitrogenResidual,
    AllelopathyInhibitory,
    AllelopathyStimulatory,
    Biofumigation,
    NematodeSuppression,
    PhysicalSupport,
    LivingMulchShade,
    WindShelter,
    NurseShade,
    ResourceCompetition,
    SharedPathogen,
    SharedPest,
    RootNicheComplementarity,
    CanopyNicheComplementarity,
    PhenologicalComplementarity,
}

/// What a rule's `subject_ref` or `object_ref` names: a crop id, a functional group of
/// `FunctionalGroups`, or a plant family as `taxonomy.family` spells it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefType {
    Taxon,
    Group,
    Family,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InteractionDirection {
    SubjectAffectsObject,
    Mutual,
}

/// Whether a rule helps, does nothing or harms, written as the bare -1, 0 or 1 of the
/// TypeScript's `Valence`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "i8", try_from = "i8")]
pub enum Valence {
    Negative,
    Neutral,
    Positive,
}

impl From<Valence> for i8 {
    fn from(valence: Valence) -> Self {
        match valence {
            Valence::Negative => -1,
            Valence::Neutral => 0,
            Valence::Positive => 1,
        }
    }
}

impl TryFrom<i8> for Valence {
    type Error = String;

    fn try_from(value: i8) -> Result<Self, Self::Error> {
        match value {
            -1 => Ok(Self::Negative),
            0 => Ok(Self::Neutral),
            1 => Ok(Self::Positive),
            _ => Err(format!("{value} isn't a valence, which is -1, 0 or 1")),
        }
    }
}

/// What a scorable rule's `effect` measures
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EffectMetric {
    Ler,
    YieldPct,
    PestDensityPct,
    NitrogenTransferPct,
}

/// The scale a planting is laid out at, the TypeScript's inline `'bed' | 'plot' | 'field'`: the
/// scales a rule holds at, and the one an interaction context asks about
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlantingScale {
    Bed,
    Plot,
    Field,
}

/// The grades that score, `ScorableGrade` in `src/types/evidence.ts`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScorableGrade {
    A,
    B,
}

/// The grade that renders as experimental, `ExperimentalGrade` in `src/types/evidence.ts`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExperimentalGrade {
    C,
}

/// The grades that render only in the folklore panel, `FolkloreGrade` in `src/types/evidence.ts`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FolkloreGrade {
    D,
    E,
}

/// A rotation constraint's grade, the TypeScript's `ScorableGrade | ExperimentalGrade`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RotationGrade {
    A,
    B,
    C,
}

/// The literal `'experimental'` an experimental rule carries
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExperimentalDisplay {
    Experimental,
}

/// The literal `'folklore-panel'` a folklore rule carries
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolkloreDisplay {
    FolklorePanel,
}

/// Where a rule's evidence holds, the first thing `rule_applies_in_context` checks
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleScope {
    pub valid_scales: Vec<PlantingScale>,
    /// `None` holds in every climate
    pub valid_koppen_codes: Option<Vec<String>>,
    pub valid_regions: Option<Vec<String>>,
    pub valid_pest_targets: Option<Vec<String>>,
    /// The tasks a grower takes on to get the effect, rendered beside the rule
    pub requires_management: Vec<String>,
    pub min_area_fraction: Option<f64>,
    pub min_stand_area_m2: Option<f64>,
    pub min_duration_days: Option<f64>,
    pub season_offset_days: f64,
}

/// A grade A or B rule, the only shape with a measured effect, and so the only one that scores
/// (`docs/ARCHITECTURE.md` 3.4). A grade A or B rule that can't cite a work is a contradiction in
/// terms, so the TypeScript types its citations as never empty. Here they're a plain `Vec`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScorableCompanionRule {
    pub id: String,
    pub subject_ref: String,
    pub subject_ref_type: RefType,
    pub object_ref: String,
    pub object_ref_type: RefType,
    pub kind: InteractionKind,
    pub direction: InteractionDirection,
    pub valence: Valence,
    pub scope: RuleScope,
    pub citations: Vec<String>,
    pub notes: Option<String>,
    /// Kept because the interactions stage weights A at 1 and B at 0.6
    pub grade: ScorableGrade,
    pub mechanism: String,
    pub effect_metric: EffectMetric,
    pub effect: Banded,
    pub study_count: u32,
    pub competition_penalty: f64,
}

/// A grade C rule, a single study or lab work, which renders as experimental and never scores
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExperimentalCompanionRule {
    pub id: String,
    pub subject_ref: String,
    pub subject_ref_type: RefType,
    pub object_ref: String,
    pub object_ref_type: RefType,
    pub kind: InteractionKind,
    pub direction: InteractionDirection,
    pub valence: Valence,
    pub scope: RuleScope,
    pub citations: Vec<String>,
    pub notes: Option<String>,
    pub grade: ExperimentalGrade,
    pub mechanism: String,
    pub display: ExperimentalDisplay,
}

/// A grade D or E rule, traditional and untested or contradicted, which renders only in the
/// folklore panel and never moves a layout (Decision Record 11)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolkloreCompanionRule {
    pub id: String,
    pub subject_ref: String,
    pub subject_ref_type: RefType,
    pub object_ref: String,
    pub object_ref_type: RefType,
    pub kind: InteractionKind,
    pub direction: InteractionDirection,
    pub valence: Valence,
    pub scope: RuleScope,
    pub citations: Vec<String>,
    pub notes: Option<String>,
    pub grade: FolkloreGrade,
    pub mechanism: Option<String>,
    pub display: FolkloreDisplay,
    pub contradicted_by: Vec<String>,
}

/// A rule of any grade, written as the one flat object its shape is.
///
/// serde can't tag this on `grade`, because A and B share a shape and so do D and E. So it's
/// untagged, and serde keeps the first shape that reads, in the order the variants are declared.
/// Each shape's grade type admits only its own grades and each shape refuses a key it doesn't
/// name, so exactly one shape reads any rule the TypeScript writes
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CompanionRule {
    Scorable(ScorableCompanionRule),
    Experimental(ExperimentalCompanionRule),
    Folklore(FolkloreCompanionRule),
}

/// The eleven fields every grade of rule carries, the TypeScript's `CompanionRuleCore`.
///
/// Each shape holds them as its own fields, since serde's `flatten` would rule out
/// `deny_unknown_fields`. A function that reads only these takes a rule of any grade through this
/// trait, as the TypeScript's `ruleAppliesInContext` takes the union
pub trait CompanionRuleCore {
    fn id(&self) -> &str;
    fn subject_ref(&self) -> &str;
    fn subject_ref_type(&self) -> RefType;
    fn object_ref(&self) -> &str;
    fn object_ref_type(&self) -> RefType;
    fn kind(&self) -> InteractionKind;
    fn direction(&self) -> InteractionDirection;
    fn valence(&self) -> Valence;
    fn scope(&self) -> &RuleScope;
    fn citations(&self) -> &[String];
    fn notes(&self) -> Option<&str>;
}

// one impl per shape, since each holds the eleven fields under the same names
macro_rules! companion_rule_core {
    ($($shape:ty),+) => {$(
        impl CompanionRuleCore for $shape {
            fn id(&self) -> &str {
                &self.id
            }
            fn subject_ref(&self) -> &str {
                &self.subject_ref
            }
            fn subject_ref_type(&self) -> RefType {
                self.subject_ref_type
            }
            fn object_ref(&self) -> &str {
                &self.object_ref
            }
            fn object_ref_type(&self) -> RefType {
                self.object_ref_type
            }
            fn kind(&self) -> InteractionKind {
                self.kind
            }
            fn direction(&self) -> InteractionDirection {
                self.direction
            }
            fn valence(&self) -> Valence {
                self.valence
            }
            fn scope(&self) -> &RuleScope {
                &self.scope
            }
            fn citations(&self) -> &[String] {
                &self.citations
            }
            fn notes(&self) -> Option<&str> {
                self.notes.as_deref()
            }
        }
    )+};
}

companion_rule_core!(
    ScorableCompanionRule,
    ExperimentalCompanionRule,
    FolkloreCompanionRule
);

impl CompanionRule {
    /// The rule's shared fields whatever its grade, for a function such as
    /// `rule_applies_in_context` that reads nothing else
    pub fn core(&self) -> &dyn CompanionRuleCore {
        match self {
            Self::Scorable(rule) => rule,
            Self::Experimental(rule) => rule,
            Self::Folklore(rule) => rule,
        }
    }
}

/// The rules in three separately typed lists, one per shape. `partition_companion_rules` alone
/// builds them, so the only route into scoring is the `scorable` list (`docs/ARCHITECTURE.md` 3.4)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionedCompanionRules {
    pub scorable: Vec<ScorableCompanionRule>,
    pub experimental: Vec<ExperimentalCompanionRule>,
    pub folklore: Vec<FolkloreCompanionRule>,
}

/// Splits the rules by grade, each list in the order the rules came
pub fn partition_companion_rules(rules: &[CompanionRule]) -> PartitionedCompanionRules {
    let mut partitioned = PartitionedCompanionRules {
        scorable: Vec::new(),
        experimental: Vec::new(),
        folklore: Vec::new(),
    };
    for rule in rules {
        match rule {
            CompanionRule::Scorable(rule) => partitioned.scorable.push(rule.clone()),
            CompanionRule::Experimental(rule) => partitioned.experimental.push(rule.clone()),
            CompanionRule::Folklore(rule) => partitioned.folklore.push(rule.clone()),
        }
    }
    partitioned
}

/// A soil-borne pathogen that makes a family wait before it returns to a bed. Where rotation
/// doesn't work at all, `min_interval_years` is `None` and `alternative_control` says what does
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RotationConstraint {
    pub id: String,
    /// The plant family the constraint binds, as `taxonomy.family` spells it
    pub group_ref: String,
    pub pathogen: String,
    pub min_interval_years: Option<u32>,
    pub inoculum_persistence_years_low: u32,
    pub inoculum_persistence_years_high: u32,
    pub rotation_effective: bool,
    pub alternative_control: Option<String>,
    pub grade: RotationGrade,
    pub citations: Vec<String>,
}

/// The plant families each functional group stands for, `FUNCTIONAL_GROUPS` in
/// `src/data/companions.ts`: a crop of one of them can stand in for the group on either end of a
/// rule. `any-crop` lists none, since every crop stands in for it. A `BTreeMap` writes its keys
/// sorted, where the TypeScript object keeps the order they were written in
pub type FunctionalGroups = BTreeMap<String, Vec<String>>;

/// Whether a crop stands at one end of a rule: by id for a taxon, by family for a family, and by
/// family through `groups` for a functional group, where `any-crop` takes every crop and a group
/// the table doesn't name takes none
pub fn rule_endpoint_matches(
    reference: &str,
    ref_type: RefType,
    crop_id: &str,
    crop_family: &str,
    groups: &FunctionalGroups,
) -> bool {
    match ref_type {
        RefType::Taxon => reference == crop_id,
        RefType::Family => reference == crop_family,
        RefType::Group => {
            reference == "any-crop"
                || groups
                    .get(reference)
                    .is_some_and(|families| families.iter().any(|family| family == crop_family))
        }
    }
}

/// `data/companions.resolved.json`, which `scripts/generate-companions-resolved.mjs` writes from
/// `src/data/companions.ts`. The library never reads the file, so a caller parses it and hands
/// the parts on
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedCompanions {
    /// `agv-companions-resolved/1`
    pub format: String,
    pub generated_from: String,
    pub rules: Vec<CompanionRule>,
    pub rotation: Vec<RotationConstraint>,
    pub functional_groups: FunctionalGroups,
}
