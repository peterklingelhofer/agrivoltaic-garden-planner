import {
  keptPerCore,
  rustAssignCanopyTier,
  rustMatureWidthAt,
  rustRecommendConstants,
} from '../../sim/rust-agro'
import type { UnsourcedCited } from '../../types/cited'
import type { Crop } from '../../types/crop'
import type { CanopyTier } from '../../types/garden'
import type { PvArray } from '../../types/pv'
import type { Fraction } from '../../types/units'

/**
 * The space stage, the crowding index, its yield penalty and the canopy tiers are
 * `crates/agv-agro/src/stages/space.rs`, tested in `crates/agv-agro/tests/stages_spec.rs`
 */

/** The most crowding may cost a crop, declared unsourced (`max_crowding_yield_penalty`) */
export const maxCrowdingYieldPenalty = (): UnsourcedCited<Fraction> =>
  rustRecommendConstants().maxCrowdingYieldPenalty

/** A bed shallower than this refuses a crop outright (`ROOT_DEPTH_FLOOR_M`) */
export const rootDepthFloorM = (): number => rustRecommendConstants().rootDepthFloorM

/** A crop's canopy width at a year of growth, `mature_width_at` */
export const matureWidthAt = (crop: Crop, targetYear: number): number =>
  rustMatureWidthAt(crop, targetYear)

const keptCanopyTier = keptPerCore(rustAssignCanopyTier)

/**
 * Which canopy layer a crop stands in under these arrays, `assign_canopy_tier`. Kept per crop and
 * array list, because the suggester asks it of every crop of every combination it weighs
 */
export const assignCanopyTier = (crop: Crop, arrays: readonly PvArray[]): CanopyTier =>
  keptCanopyTier(crop, arrays)
