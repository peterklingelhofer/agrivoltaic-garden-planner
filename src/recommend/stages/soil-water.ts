import {
  keptPerCore,
  rustDroughtPenaltyFor,
  rustHardPhEnvelope,
  rustRecommendConstants,
  rustSoilWaterStage,
  type SoilWaterOutcome,
} from '../../sim/rust-agro'
import type { Crop } from '../../types/crop'
import type { Bed } from '../../types/garden'
import type { Site } from '../../types/site'
import type { Fraction } from '../../types/units'

/**
 * The soil and water stage is `crates/agv-agro/src/stages/soil_water.rs` (`soil_water_stage`,
 * `hard_ph_envelope`, `drought_penalty_for`), tested in `crates/agv-agro/tests/gates_spec.rs`
 */
export type { SoilWaterOutcome }

/**
 * The band a vegetable bed is usually limed to, which a map pH is measured against in words:
 * `LIMED_BED_PH_MIN` and `LIMED_BED_PH_MAX`, read once per core through `recommend_constants`
 */
export const limedBedPh = (): { readonly min: number; readonly max: number } => {
  const constants = rustRecommendConstants()
  return { min: constants.limedBedPhMin, max: constants.limedBedPhMax }
}

const keptHardPhEnvelope = keptPerCore(rustHardPhEnvelope)

/**
 * The single test for "this crop's pH is physiology, not a preference", `hard_ph_envelope`. Kept
 * per crop record, because the pair engine asks it of both crops of every pair it weighs
 */
export const hardPhEnvelope = (crop: Crop): boolean => keptHardPhEnvelope(crop)

const keptDroughtPenaltyFor = keptPerCore(rustDroughtPenaltyFor)

/**
 * What a dry site costs a drought-sensitive crop in a bed nobody waters, `drought_penalty_for`,
 * kept as `hardPhEnvelope` is
 */
export const droughtPenaltyFor = (crop: Crop, bed: Bed, site: Site): Fraction =>
  keptDroughtPenaltyFor(crop, bed, site)

/** A crop's pH fit and drought penalty in one bed, with what limits it, `soil_water_stage` */
export const soilWaterStage = (crop: Crop, bed: Bed, site: Site): SoilWaterOutcome =>
  rustSoilWaterStage(crop, bed, site)
