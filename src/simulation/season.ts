import {
  rustSimulateSeason,
  type SeasonResult,
  type SimulateSeasonInput,
  type TriedRule,
} from '../sim/rust-agro'

/**
 * One season of the garden, on one year, is `simulate_season` in
 * `crates/agv-agro/src/simulation/season.rs`, tested in `crates/agv-agro/tests/season_spec.rs`.
 * Per planting, in the order a grower meets them: the ground can refuse it (rotation), the climate
 * and the soil can, the bed's light can refuse it, the year's frost can kill it, its season can be
 * too short, and only then is there a harvest, drawn inside the literature's band (Decision Records
 * 7 and 14). It reads the catalog and the rules the core was handed at install
 */
export type { SeasonResult, TriedRule }

/** One season on one year, `simulate_season`, from the tables the core holds */
export const simulateSeason = (input: SimulateSeasonInput): SeasonResult =>
  rustSimulateSeason(input)
