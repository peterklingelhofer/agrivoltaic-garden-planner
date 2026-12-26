import {
  type LightGateOutcome,
  keptPerCore,
  rustLightForCrop,
  rustLightGate,
  rustRecommendConstants,
  rustSeasonLightFor,
} from '../../sim/rust-agro'
import type { UnsourcedCited } from '../../types/cited'
import type { Crop } from '../../types/crop'
import type { BedLight, SeasonLight } from '../../types/light'
import type { ExceedancePercentile, Site } from '../../types/site'

/**
 * The light gate, the season light it reads, a crop's reading of a bed's light at its own height
 * and the shade-benefit bonus are `crates/agv-agro/src/stages/light.rs` (`light_gate`,
 * `season_light_for`, `light_for_crop`, `shade_benefit_bonus_claim`), tested in
 * `crates/agv-agro/tests/gates_spec.rs`
 */
export type { LightGateOutcome }

/**
 * The three numbers the shade-benefit bonus is built from, declared unsourced
 * (`shade_benefit_bonus_claim`)
 */
export const shadeBenefitBonusClaim = (): UnsourcedCited<{
  readonly maxBonus: number
  readonly heatDayThreshold: number
  readonly heatDaySaturation: number
}> => rustRecommendConstants().shadeBenefitBonusClaim

const keptLightForCrop = keptPerCore(rustLightForCrop)

/**
 * A bed's light as a crop meets it, at the crop's own height, `light_for_crop`. A light with no
 * planes above the ground is handed back as it is, as the Rust borrows it
 */
export const lightForCrop = (light: BedLight, crop: Crop): BedLight =>
  light.atHeights.length === 0 ? light : keptLightForCrop(light, crop)

const keptSeasonLightFor = keptPerCore(rustSeasonLightFor)

/**
 * The light a crop sees over its own season in a bed, `season_light_for`. Kept per crop, light and
 * site, because the pair engine asks it of the same few crops thousands of times a pass
 */
export const seasonLightFor = (
  crop: Crop,
  light: BedLight,
  site: Site,
  percentile: ExceedancePercentile,
): SeasonLight => keptSeasonLightFor(crop, light, site, percentile)

/** Whether a crop gets the light it needs in a bed, and how well the light fits it, `light_gate` */
export const lightGate = (
  crop: Crop,
  light: BedLight,
  site: Site,
  percentile: ExceedancePercentile,
): LightGateOutcome => rustLightGate(crop, light, site, percentile)
