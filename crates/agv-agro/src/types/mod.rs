//! The planner's nouns as plain data: the site, the crop, the garden plot and the light a bed
//! gets, mirroring `src/types/*.ts` field for field so a value crosses the boundary as the JSON
//! the TypeScript already writes.
//!
//! A branded number is an `f64`, and a count or a month number is a `u32`. A TypeScript
//! `T | null` is an `Option` written as `null`, and an optional `field?: T` is an `Option` left
//! out of the JSON while it's `None`, as `JSON.stringify` leaves out an `undefined`. A tagged
//! union is an internally tagged enum, so every value is the one flat object the TypeScript
//! writes

mod companion;
mod crop;
mod economy;
mod energy;
mod garden;
mod geo;
mod light;
mod pv;
mod recommend;
mod simulation;
mod site;
mod weather;

pub use companion::{
    partition_companion_rules, rule_endpoint_matches, CompanionRule, CompanionRuleCore,
    EffectMetric, ExperimentalCompanionRule, ExperimentalDisplay, ExperimentalGrade,
    FolkloreCompanionRule, FolkloreDisplay, FolkloreGrade, FunctionalGroups, InteractionDirection,
    InteractionKind, PartitionedCompanionRules, PlantingScale, RefType, ResolvedCompanions,
    RotationConstraint, RotationGrade, RuleScope, ScorableCompanionRule, ScorableGrade, Valence,
};
pub use crop::{
    CanopyShape, ChillRequirement, Crop, CropTaxonomy, CycleLength, DimensionRange, DliClass,
    DtmReference, EcocropEnvelope, FullSunYield, Licensed, LifeCycle, LightRequirement,
    MatureFootprint, PerennialHarvest, PhotoperiodResponse, PhotoperiodTrigger, PlantHabit,
    PollinatorDependence, PollinatorForage, RootProfile, RootStratum, SowWindow, Spacing,
    SupportRequirement, ThermalRequirement, Trapezoid, WildlifeValue, YieldBasis,
};
pub use economy::{
    EconomyInputs, PriceInUse, RetailPrice, TypedCost, TypedPayback, TypedPrice, UserSourceId,
};
pub use energy::{
    ArrayEnergy, CellTemperatureModel, FaimanCoefficients, InverterModel, LossComponent,
    PvChainOptions, PvEnergyReport, ReferenceSystem, SapmThermalCoefficients, SystemLoss,
};
pub use garden::{
    Bed, CanopyTier, GardenPlot, GroundCover, Irrigation, IrrigationMethod, MicroclimateModifier,
    MicroclimateModifierKind, Obstruction, Planting, PlantingRole, WaterHarvestingElement,
    WaterHarvestingScale,
};
pub use geo::{LatLon, Polygon2D, Polygon3D, Vec2M, Vec3M};
pub use light::{
    BedLight, BedLightAtHeight, GrowingWindow, LightHomogeneity, RasterQuality, SeasonLight,
};
pub use pv::{
    Backsheet, DerivedArrayMetrics, ModuleSpec, Occluder, PvArray, RowGeometry, TrackerConfig,
};
pub use recommend::{
    CropRecommendation, EcocropParameter, LimitingFactor, LimitingFactorKind, PhotoperiodRefusal,
    PipelineStage, RecommendationSet, RecommendationVerdict, ScoreBreakdown,
};
pub use simulation::{
    Advice, OutcomeKind, PaybackYears, PlantingOutcome, SeasonEconomy, SeasonRecord, SeasonReport,
    SimulationState, Trial, YearChoice, YearSummary,
};
pub use site::{
    ByPercentile, ChillAccumulation, ChillMetric, ExceedancePercentile, FrostExceedanceCurve,
    HardinessBasis, HardinessIndexTerm, HardinessIndexVariable, HardinessRating, SeasonGdd, Site,
    SoilDrainage, SoilProfile, SoilSource, SoilTexture, TimezoneBasis,
};
pub use weather::{ClimateNormals, ClosureComponent, SkySubdivision, WeatherSourceId, WeatherYear};
