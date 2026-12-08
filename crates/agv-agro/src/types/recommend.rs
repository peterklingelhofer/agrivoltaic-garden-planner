//! Why a crop was refused or marked down, mirroring the first half of `src/types/recommend.ts`:
//! the stage that spoke, the cause as a tagged record, how close the crop came and the sentence a
//! grower reads.
//!
//! The second half is what the pipeline returns: a passing crop's score, the verdict, one crop's
//! recommendation in one bed and the bed's ranked set. `YieldEstimate` and `YieldCaveat`, which sit
//! between the two halves in the TypeScript, are `crate::shade_response`'s

use serde::{Deserialize, Serialize};

use super::companion::ScorableCompanionRule;
use super::light::SeasonLight;
use crate::shade_response::YieldEstimate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PipelineStage {
    SiteResolution,
    ClimateGate,
    LightGate,
    SoilWater,
    SpaceStructure,
    Interactions,
    Rank,
}

/// The four ECOCROP parameters the climate gate scores (`src/types/crop.ts`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EcocropParameter {
    Temperature,
    Rainfall,
    CycleLength,
    Koppen,
}

/// Why the day length refuses a short-day crop: its run of short days starts too late for a
/// harvest before the first fall freeze, or at this latitude days never get, or never stay, short
/// enough for its days to a harvest (Decision Record 29)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PhotoperiodRefusal {
    Frost,
    Latitude,
}

/// The cause, tagged by `kind` as the TypeScript union is, with the one or two fields a kind
/// carries beside it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LimitingFactorKind {
    FaoEcocrop {
        parameter: EcocropParameter,
    },
    Hardiness,
    Chill,
    Photoperiod {
        reason: PhotoperiodRefusal,
    },
    ColdWinter,
    SeasonGdd,
    DliMinimum {
        month: u32,
    },
    DliDisorderCeiling {
        month: u32,
    },
    DliSurvivalCeiling,
    MaxDesignRsr,
    SoilPh,
    Water,
    Footprint,
    RootDepth,
    Rotation {
        pathogen: String,
    },
    #[serde(rename_all = "camelCase")]
    SharedPestOrPathogen {
        with_crop_id: String,
    },
    LowCombinedScore,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitingFactor {
    pub stage: PipelineStage,
    pub cause: LimitingFactorKind,
    /// How close the crop came, 0 to 1, read by the ranking as a membership
    pub membership: f64,
    pub explanation: String,
}

impl EcocropParameter {
    /// The parameter as the TypeScript union spells it, the string serde writes, for the sentences
    /// that name it
    pub const fn as_str(self) -> &'static str {
        match self {
            EcocropParameter::Temperature => "temperature",
            EcocropParameter::Rainfall => "rainfall",
            EcocropParameter::CycleLength => "cycle-length",
            EcocropParameter::Koppen => "koppen",
        }
    }
}

/// The terms of a passing crop's score beside their weighted total, so the interface can show
/// what the total is made of (`crate::recommend::score`)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreBreakdown {
    pub light_fit: f64,
    /// Kept separate from `light_fit` so the interface can attribute it to the water-limitation
    /// gate
    pub shade_benefit_bonus: f64,
    pub climate_fit: f64,
    pub soil_fit: f64,
    pub interaction_bonus: f64,
    pub competition_penalty: f64,
    pub user_preference_match: f64,
    pub total: f64,
}

/// What the pipeline says about one crop in one bed, tagged by `verdict` as the TypeScript union
/// is. A crop past every gate carries its score and its yield band, and anything short of a clean
/// recommendation names what holds it back
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "kebab-case")]
pub enum RecommendationVerdict {
    Recommended {
        score: ScoreBreakdown,
        estimate: YieldEstimate,
    },
    Marginal {
        score: ScoreBreakdown,
        estimate: YieldEstimate,
        limiting: LimitingFactor,
    },
    Excluded {
        limiting: LimitingFactor,
    },
}

/// One crop in one bed. The interface in `src/types/recommend.ts` lists `outcome` before the two
/// lists, and the pipeline builds every one with `outcome` last, which is the order here and in the
/// JSON
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRecommendation {
    pub crop_id: String,
    /// Always `None` from the pipeline, which ranks species
    pub cultivar_id: Option<String>,
    pub bed_id: String,
    /// The season's light the light gate read, kept on every verdict, an exclusion included
    pub light: SeasonLight,
    /// The grade A and B rules that fired for this crop here
    pub supporting_rules: Vec<ScorableCompanionRule>,
    /// Preconditions from the applied rules' scope, each once, rendered inline
    pub requires_management: Vec<String>,
    pub outcome: RecommendationVerdict,
}

/// One bed's crops in rank order
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationSet {
    pub bed_id: String,
    pub ranked: Vec<CropRecommendation>,
    pub generated_at_stage: PipelineStage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cause_writes_its_kind_and_its_fields_as_the_typescript_does() {
        let cause = LimitingFactorKind::SharedPestOrPathogen {
            with_crop_id: "tomato".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&cause).unwrap(),
            r#"{"kind":"shared-pest-or-pathogen","withCropId":"tomato"}"#
        );
        let month: LimitingFactorKind =
            serde_json::from_str(r#"{"kind":"dli-minimum","month":7}"#).unwrap();
        assert_eq!(month, LimitingFactorKind::DliMinimum { month: 7 });
        let ecocrop: LimitingFactorKind =
            serde_json::from_str(r#"{"kind":"fao-ecocrop","parameter":"cycle-length"}"#).unwrap();
        assert_eq!(
            ecocrop,
            LimitingFactorKind::FaoEcocrop {
                parameter: EcocropParameter::CycleLength
            }
        );
        assert_eq!(
            serde_json::to_string(&PipelineStage::SpaceStructure).unwrap(),
            r#""space-structure""#
        );
    }
}
