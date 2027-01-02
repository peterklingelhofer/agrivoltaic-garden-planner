//! A crop as the catalog resolves it, from `src/types/crop.ts`. The Laub curve types of that
//! module are `crate::laub`'s.
//!
//! The catalog writes every field of a crop, `null` where it's empty, so nothing here is left out
//! of the JSON when it's `None`

use serde::{Deserialize, Serialize};

use super::garden::PlantingRole;
use super::geo::Polygon2D;
use super::light::GrowingWindow;
use super::site::ChillMetric;
use crate::band::Interval;
use crate::cited::Cited;
use crate::laub::LaubCropGroup;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DliClass {
    UnderstoryHerbs,
    LeafyGreens,
    ForagesC3Pasture,
    CaneBushBerries,
    Strawberry,
    Brassicas,
    RootTuber,
    Solanaceae,
    Cucurbits,
    Alliums,
    GrainLegumes,
    C3Cereals,
    CornC4,
}

/// How much of a crop's yield rests on an insect visit, in the classes Klein et al. 2007 use. It
/// says what the crop needs and nothing about what it gives back
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PollinatorDependence {
    Essential,
    Great,
    Modest,
    Little,
    None,
}

/// What the plant offers flower-visiting insects in return, the other direction
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PollinatorForage {
    High,
    Some,
    None,
}

/// The TypeScript types both records as `InferredCited`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WildlifeValue {
    pub dependence: Cited<PollinatorDependence>,
    pub forage: Cited<PollinatorForage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifeCycle {
    Annual,
    Biennial,
    Perennial,
    WoodyPerennial,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trapezoid {
    pub absolute_min: f64,
    pub optimum_min: f64,
    pub optimum_max: f64,
    pub absolute_max: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleLength {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EcocropEnvelope {
    pub temperature_c: Trapezoid,
    pub annual_rainfall_mm: Trapezoid,
    pub soil_ph: Trapezoid,
    pub cycle_length_days: CycleLength,
    pub koppen_codes: Vec<String>,
    /// The works the trapezoids are transcribed from, so a crop-against-crop verdict can cite them
    pub citations: Vec<String>,
}

/// The TypeScript types the floor, the target, the survival ceiling and the design ceiling as
/// `SourcedCited`, any record but `unsourced`, and the disorder ceiling as any record
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightRequirement {
    pub dli_min_mol_m2_day: Cited<f64>,
    pub dli_target_mol_m2_day: Cited<f64>,
    /// An advisory ceiling: the light gate still passes the crop, with a cultivar-and-airflow
    /// caveat
    pub dli_max_before_disorder_mol_m2_day: Option<Cited<f64>>,
    /// A ceiling the light gate refuses at, set only where a cited work measured this crop's own
    /// survival falling at or above this season-mean DLI
    pub dli_max_before_survival_loss_mol_m2_day: Option<Cited<f64>>,
    pub max_design_rsr: Cited<f64>,
    pub shade_benefiting_when_water_limited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlantHabit {
    Rosette,
    UprightHerb,
    Bush,
    ViningGround,
    ViningTrellised,
    Caned,
    ColumnarTree,
    VaseTree,
    SpreadingTree,
    Groundcover,
    ClumpingGrass,
    Rhizomatous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CanopyShape {
    Sphere,
    Hemisphere,
    Ellipsoid,
    Cone,
    Cylinder,
    Columnar,
    Vase,
    Spreading,
    FlatDisc,
    Irregular,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SupportRequirement {
    None,
    Stake,
    Cage,
    Trellis,
    Arbor,
    Espalier,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionRange {
    pub min_m: f64,
    pub typical_m: f64,
    pub max_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatureFootprint {
    pub habit: PlantHabit,
    pub canopy_shape: CanopyShape,
    pub height_m: DimensionRange,
    pub width_m: DimensionRange,
    pub canopy_base_height_m: f64,
    pub leaf_area_index: f64,
    pub light_extinction_k: f64,
    pub deciduous: bool,
    pub years_to_mature: Option<f64>,
    pub support: SupportRequirement,
    pub footprint_polygon: Option<Polygon2D>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RootStratum {
    Shallow,
    Medium,
    Deep,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootProfile {
    pub max_effective_depth_m: f64,
    pub depletion_fraction: f64,
    pub stratum: RootStratum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DtmReference {
    Sow,
    Transplant,
}

/// A perennial's own picking season, from an extension harvest calendar read against the source
/// region's median last spring freeze (NOAA 1991-2020 climate normals), tagged by `kind`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum PerennialHarvest {
    /// `after_freeze_days` counts from the source region's median last spring freeze, and
    /// `source_season_days` is that region's median frost-free season. An offset before that
    /// season, or one past it, counts unscaled from the site's spring or fall freeze, and one
    /// inside it lands at the same share of the site's own season. Picking then runs the crop's
    /// `harvest_duration_days`, unscaled
    AfterLastFreeze {
        after_freeze_days: f64,
        source_season_days: f64,
        citations: Vec<String>,
    },
    /// Picked right through the growing season, the last spring freeze to the first fall freeze
    WholeSeason { citations: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalRequirement {
    pub gdd_base_c: f64,
    pub gdd_upper_cutoff_c: Option<f64>,
    pub gdd_to_maturity: f64,
    pub days_to_maturity: f64,
    pub dtm_reference: DtmReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChillRequirement {
    pub metric: ChillMetric,
    pub amount: f64,
}

/// What days shorter than the critical length start
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PhotoperiodResponse {
    Flowering,
    StorageOrgan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoperiodTrigger {
    pub triggers: PhotoperiodResponse,
    /// In the hours `dayLengthHours` counts, the geometric day with no twilight
    pub critical_hours: f64,
    pub critical_citations: Vec<String>,
    /// From the first day shorter than the critical length to a first harvest
    pub to_harvest_days: f64,
    pub to_harvest_citations: Vec<String>,
}

/// Row spacing is a field convention. A bed is planted on the equidistant grid
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spacing {
    pub in_row_cm: f64,
    pub between_rows_cm: f64,
    pub equidistant_cm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropTaxonomy {
    pub accepted_name: String,
    pub family: String,
    pub common_names: Vec<String>,
    pub synonyms: Vec<String>,
    pub gbif_taxon_key: Option<String>,
    pub wikidata_qid: Option<String>,
}

/// The days of the year a sowing may fall between
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SowWindow {
    pub earliest: f64,
    pub latest: f64,
}

/// The source and license a record is used under, from `src/types/evidence.ts`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Licensed {
    pub source_id: String,
    pub license: String,
    pub attribution: String,
    pub viral_license: bool,
}

/// What a full-sun yield weighs where that isn't the crop as picked
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum YieldBasis {
    #[serde(rename = "dried leaf")]
    DriedLeaf,
    #[serde(rename = "seed")]
    Seed,
}

/// A crop's full-sun yield on record: the cited band in kg/m² a season, and its basis where it has
/// one
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FullSunYield {
    #[serde(flatten)]
    pub record: Cited<Interval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<YieldBasis>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crop {
    pub id: String,
    pub taxonomy: CropTaxonomy,
    pub life_cycle: LifeCycle,
    /// The function the catalog curates the species for, `None` when it's grown for its own yield
    pub role: Option<PlantingRole>,
    /// What it asks of pollinators and what it offers them, derived in `catalog/wildlife.ts`
    pub wildlife: WildlifeValue,
    pub laub_group: LaubCropGroup,
    /// Why the group is an analogy for this crop, where it is one, or what field trials under
    /// panels measured for a crop the group does hold. `None` for a crop with neither
    pub laub_group_note: Option<String>,
    /// The crop's yield in full sun in kg/m² a season, the lowest to the highest of the published
    /// figures in `docs/crop-yields.json`, which `estimate_yield` scales the relative band by.
    /// `None` for a crop the record has no figure for, and for a crop written before the field
    #[serde(default)]
    pub full_sun_yield: Option<FullSunYield>,
    pub dli_class: DliClass,
    pub envelope: EcocropEnvelope,
    pub light: LightRequirement,
    pub thermal: Option<ThermalRequirement>,
    pub chill: Option<ChillRequirement>,
    /// For a crop whose cultivars respond to day length. `None` means no day-length gate
    /// (`photoperiodGate`)
    pub photoperiod: Option<PhotoperiodTrigger>,
    pub cold_hardiness_min_c: Option<Cited<f64>>,
    /// Recorded wild only where winters are cold, so a site whose coldest month stays above the
    /// chilling ceiling refuses it (`coldWinterGate`)
    pub cold_winter_only: bool,
    pub footprint: MatureFootprint,
    pub roots: RootProfile,
    pub spacing: Spacing,
    pub window: GrowingWindow,
    pub sow_window: Option<SowWindow>,
    /// Sown late enough to finish at the first fall freeze, so the calendar dates it from the
    /// autumn end (Brussels sprouts, whose sprouts form in cool weather and sweeten after frost)
    pub fall_harvest: bool,
    pub frost_offset_days: f64,
    pub min_soil_temp_c: f64,
    pub harvest_duration_days: f64,
    /// A perennial's own harvest calendar, anchored to the site's frost dates. `None` keeps the
    /// catalog window
    pub perennial_harvest: Option<PerennialHarvest>,
    pub succession_interval_days: Option<f64>,
    pub nitrogen_fixing: bool,
    pub provenance: Licensed,
}

impl Crop {
    /// `cropLabel` from `src/data/crops.ts`: the name a gardener would use, the first common name,
    /// so the sentences a stage writes name the crop as the pickers do. It falls back to the id,
    /// which is a working answer where a blank isn't
    pub fn label(&self) -> &str {
        self.taxonomy
            .common_names
            .first()
            .map_or(self.id.as_str(), String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{Crop, FullSunYield, YieldBasis};
    use crate::cited::Cited;

    type Checked = Result<(), serde_json::Error>;

    const CATALOG: &str = include_str!("../../../../data/crops.resolved.json");

    fn keys(value: &Value) -> Vec<&str> {
        let mut keys: Vec<&str> = value
            .as_object()
            .map(|object| object.keys().map(String::as_str).collect())
            .unwrap_or_default();
        keys.sort_unstable();
        keys
    }

    /// One `fullSunYield` read as a derived record and its basis, and written back with the same keys
    /// and values
    fn reads_back(written: &Value) -> Checked {
        let read: FullSunYield = serde_json::from_value(written.clone())?;
        assert!(matches!(read.record, Cited::Derived { .. }), "{written}");
        let back = serde_json::to_value(&read)?;
        assert_eq!(keys(&back), keys(written));
        for end in ["lower", "upper"] {
            assert_eq!(back["value"][end].as_f64(), written["value"][end].as_f64());
        }
        for field in [
            "provenance",
            "tier",
            "citations",
            "derivation",
            "caveat",
            "basis",
        ] {
            assert_eq!(back[field], written[field], "{field}");
        }
        Ok(())
    }

    /// `fullSunYield` as the TypeScript's `citedDerived` writes it, on a crop of the regenerated
    /// `data/crops.resolved.json`: every crop there that carries one, and the first crop with one
    /// written in, so the check runs while the yield record is still empty
    #[test]
    fn a_full_sun_yield_reads_as_the_typescript_writes_it() -> Checked {
        let document: Value = serde_json::from_str(CATALOG)?;
        let crops = document["crops"].as_array().cloned().unwrap_or_default();
        let mut first = crops.first().cloned().unwrap_or_else(|| json!({}));
        first["fullSunYield"] = json!({
            "provenance": "derived",
            "value": { "lower": 3.255, "upper": 6 },
            "tier": "B",
            "citations": ["fixture-guide-a", "fixture-guide-b"],
            "derivation": "Two guidance figures converted by the spacing or the area each source gives",
            "caveat": "A full-sun yield from published figures, guidance tables and surveys, each converted to kilograms per square meter by the spacing or the area its source gives",
        });
        let carried = crops.iter().filter(|crop| !crop["fullSunYield"].is_null());
        for crop in std::iter::once(&first).chain(carried) {
            let read: Crop = serde_json::from_value(crop.clone())?;
            assert!(read.full_sun_yield.is_some(), "{}", read.id);
            reads_back(&crop["fullSunYield"])?;
        }
        let written = serde_json::from_value::<Crop>(first.clone())?
            .full_sun_yield
            .expect("the written full-sun yield reads");
        let Cited::Derived { value, .. } = written.record else {
            panic!("the written full-sun yield reads as derived")
        };
        assert_eq!((value.lower, value.upper), (3.255, 6.0));
        assert_eq!(written.basis, None);
        first["fullSunYield"]["basis"] = json!("dried leaf");
        reads_back(&first["fullSunYield"])?;
        assert_eq!(
            serde_json::from_value::<Crop>(first.clone())?
                .full_sun_yield
                .and_then(|full_sun| full_sun.basis),
            Some(YieldBasis::DriedLeaf)
        );

        // a null, and a crop written before the field, read as no full-sun yield
        first["fullSunYield"] = Value::Null;
        assert_eq!(
            serde_json::from_value::<Crop>(first.clone())?.full_sun_yield,
            None
        );
        if let Some(object) = first.as_object_mut() {
            object.remove("fullSunYield");
        }
        assert_eq!(serde_json::from_value::<Crop>(first)?.full_sun_yield, None);
        Ok(())
    }
}
