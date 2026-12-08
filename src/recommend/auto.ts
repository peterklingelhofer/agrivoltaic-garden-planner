import {
  type AutoRecommendInput,
  type BedPlan,
  type CropPlan,
  type GardenPlan,
  type PlanBedInput,
  rustAutoRecommend,
  rustPlanBed,
} from '../sim/rust-agro'
import type { BedLight } from '../types/light'

/**
 * A bed's plan, the ranking beside each crop's calendar and the bed's, is `plan_bed` in
 * `crates/agv-agro/src/recommend/auto.rs`, and the garden's is `auto_recommend`, both tested in
 * `crates/agv-agro/tests/recommend_spec.rs`. Both read the tables the core was handed at install
 */
export type { AutoRecommendInput, BedPlan, CropPlan, GardenPlan, PlanBedInput }

/**
 * One bed, `plan_bed`. Exposed on its own so a caller can walk the beds a chunk at a time and
 * abandon the walk between beds: nothing here holds state across calls
 */
export const planBed = (input: PlanBedInput, light: BedLight): BedPlan => rustPlanBed(input, light)

/**
 * The single entry point the front end calls the moment a site, a plot and a light solution
 * exist, `auto_recommend`. Pure and deterministic: same inputs, same plan
 */
export const autoRecommend = (input: AutoRecommendInput): GardenPlan => rustAutoRecommend(input)
