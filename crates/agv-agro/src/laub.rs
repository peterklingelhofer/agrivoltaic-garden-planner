//! The nine Laub et al. 2022 crop-group curves as Table S2 publishes them, ported from
//! `laubCurve` in `src/data/crops.ts`.
//!
//! Decision Record 6: yield follows season-cumulative relative shade ratio (RSR) through one curve
//! per crop group. The predictions and their 95% confidence bounds are verbatim, so the tabulated
//! anchors drive interpolation directly. The b1 coefficients are an algebraic recovery Laub never
//! published, so nothing evaluates them, and they travel as a record labeled derived.
//!
//! The table is `docs/laub-2022-table-s2.json`, compiled in and parsed once. The TypeScript
//! generator reads the same file, so the two sides can't hold different numbers

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::cited::{cited_derived, cited_verbatim, Cited, DataTier};

/// The planner's names for the nine groups. The JSON spells them in camelCase and calls the last
/// one plain `corn`, which `row` maps
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaubCropGroup {
    Berries,
    Fruits,
    FruityVegetables,
    Forages,
    LeafyVegetables,
    TubersRootCrops,
    C3Cereals,
    GrainLegumes,
    CornC4,
}

impl LaubCropGroup {
    /// The name the yield messages print, the same string serde writes
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Berries => "berries",
            Self::Fruits => "fruits",
            Self::FruityVegetables => "fruity-vegetables",
            Self::Forages => "forages",
            Self::LeafyVegetables => "leafy-vegetables",
            Self::TubersRootCrops => "tubers-root-crops",
            Self::C3Cereals => "c3-cereals",
            Self::GrainLegumes => "grain-legumes",
            Self::CornC4 => "corn-c4",
        }
    }

    fn row(self) -> &'static GroupRow {
        let groups = &table().groups;
        match self {
            Self::Berries => &groups.berries,
            Self::Fruits => &groups.fruits,
            Self::FruityVegetables => &groups.fruity_vegetables,
            Self::Forages => &groups.forages,
            Self::LeafyVegetables => &groups.leafy_vegetables,
            Self::TubersRootCrops => &groups.tubers_root_crops,
            Self::C3Cereals => &groups.c3_cereals,
            Self::GrainLegumes => &groups.grain_legumes,
            Self::CornC4 => &groups.corn,
        }
    }
}

/// One tabulated shade level: the prediction and its 95% confidence bounds, each a fraction of
/// full yield
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaubAnchor {
    pub rsr: f64,
    pub relative_yield: f64,
    pub ci_low: f64,
    pub ci_high: f64,
}

/// `log10(Y/100) = b1*RSR + b2*RSR^2` with RSR in percent. b2 is shared by all nine groups,
/// because Table 1's reduced model eliminates the RSR^2 x crop type interaction (p = 0.3932)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaubCoefficients {
    pub b1_per_percent_rsr: f64,
    pub b2_per_percent_rsr_squared: f64,
}

/// Table S2 tabulates 95% confidence intervals and never prediction intervals, so this has one
/// value and a caller can't name the wrong one (Decision Record 7)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaubIntervalKind {
    #[serde(rename = "confidence-95")]
    Confidence95,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaubCurve {
    pub group: LaubCropGroup,
    pub study_count: u32,
    /// The RSR of the highest tabulated prediction, `None` where the curve only declines. Taken
    /// from the predictions, because the JSON's `benefitOptimumRsrPercent` carries the paper's
    /// prose figure of 25% for fruits, which its own Table S2 contradicts (Decision Record 6)
    pub peak_rsr: Option<f64>,
    /// The crop's own reason for reading this curve where its group is an analogy: a crop the
    /// meta-analysis excluded, a harvested organ its trials didn't measure, or a family no group
    /// holds. It travels on the anchors' caveat and reaches the reader as a yield caveat
    pub group_note: Option<String>,
    pub interval_kind: LaubIntervalKind,
    pub anchors: Cited<Vec<LaubAnchor>>,
    /// Recovered algebraically and published nowhere, so `laub_curve` makes this record derived,
    /// and its caveat says never to quote them as Laub's
    pub coefficients: Cited<LaubCoefficients>,
}

pub fn laub_curve(group: LaubCropGroup, group_note: Option<&str>) -> LaubCurve {
    let table = table();
    let row = group.row();
    let peak_at = argmax(&row.predicted);
    let anchors = table
        .rsr_levels
        .iter()
        .enumerate()
        .map(|(index, percent)| LaubAnchor {
            rsr: percent / 100.0,
            relative_yield: row.predicted.get(index).copied().unwrap_or(0.0) / 100.0,
            ci_low: row.ci_low.get(index).copied().unwrap_or(0.0) / 100.0,
            ci_high: row.ci_high.get(index).copied().unwrap_or(0.0) / 100.0,
        })
        .collect();
    let caveat = match group_note {
        None => table.author_caveat_verbatim.clone(),
        Some(note) => format!("{} {note}", table.author_caveat_verbatim),
    };
    LaubCurve {
        group,
        study_count: row.studies,
        // an interior maximum only: where the curve declines from the lowest tabulated level
        // there's no peak to report, and naming the first level would read as one
        peak_rsr: if peak_at == 0 {
            None
        } else {
            table.rsr_levels.get(peak_at).map(|percent| percent / 100.0)
        },
        group_note: group_note.map(str::to_owned),
        interval_kind: LaubIntervalKind::Confidence95,
        anchors: cited_verbatim(
            anchors,
            DataTier::A,
            &["laub2022-shade-meta"],
            Some(caveat.as_str()),
        ),
        coefficients: cited_derived(
            LaubCoefficients {
                b1_per_percent_rsr: row.b1_per_percent_rsr,
                b2_per_percent_rsr_squared: table.model.b2_per_percent_rsr,
            },
            DataTier::A,
            &["laub2022-shade-meta", "laub2021-shade-dataset"],
            "Recovered algebraically from the 162 published Table S2 points plus the verbatim model specification, reproducing every point to within 0.07 pp",
            Some("Published nowhere: not in the article, the supplement or the Zenodo dataset. Cite as derived from Laub et al. 2022, never as quoted from it"),
        ),
    }
}

pub fn laub_study_count(group: LaubCropGroup) -> u32 {
    group.row().studies
}

/// The first index of the largest value, as `scripts/generate-laub.mjs` computes it, so a tie
/// keeps the lower shade level
fn argmax(values: &[f64]) -> usize {
    let mut best = 0;
    for (index, value) in values.iter().enumerate().skip(1) {
        if *value > values[best] {
            best = index;
        }
    }
    best
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TableS2 {
    rsr_levels: Vec<f64>,
    model: Model,
    groups: Groups,
    author_caveat_verbatim: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    b2_per_percent_rsr: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Groups {
    berries: GroupRow,
    fruits: GroupRow,
    fruity_vegetables: GroupRow,
    forages: GroupRow,
    leafy_vegetables: GroupRow,
    c3_cereals: GroupRow,
    tubers_root_crops: GroupRow,
    grain_legumes: GroupRow,
    corn: GroupRow,
}

/// The JSON's `benefitOptimumRsrPercent` and `class` are left out on purpose. The peak comes from
/// `predicted`, as it does in TypeScript
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupRow {
    studies: u32,
    b1_per_percent_rsr: f64,
    predicted: Vec<f64>,
    ci_low: Vec<f64>,
    ci_high: Vec<f64>,
}

fn table() -> &'static TableS2 {
    static TABLE: OnceLock<TableS2> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(include_str!("../../../docs/laub-2022-table-s2.json"))
            .expect("docs/laub-2022-table-s2.json holds Table S2 in the shape TableS2 reads")
    })
}
