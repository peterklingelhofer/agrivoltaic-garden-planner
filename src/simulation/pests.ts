import { unsourcedClaim } from '../types/cited'
import type { Fraction } from '../types/units'

/**
 * What pests cost a harvest is `crates/agv-agro/src/simulation/pests.rs`, tested in
 * `crates/agv-agro/tests/simulation_spec.rs`, where the season reads it. The seasons panel words a
 * planting's pest share with the same scale, and the sources step lists its claim, so those two
 * stay here
 */

/**
 * The one number in the season simulation with no source, declared as such.
 *
 * The companion rules measure pest DENSITY, and nothing in this repository publishes what a given
 * density costs a harvest: that is a dose-response curve per pest and per crop that the corpus
 * doesn't hold. It's a scale: which practice suppresses pests, and by how much, is read off
 * the rules themselves, and it appears in the provenance ledger with the other gaps
 */
export const PEST_YIELD_LOSS_AT_FULL_PRESSURE = unsourcedClaim(
  0.4 as Fraction,
  'The companion rules measure pest density, and no cited source converts a density into a share of harvest lost. Four tenths of a crop at full pressure is a scale chosen so that a bed hemmed in by its own family still brings something in',
)

export const pestYieldLoss = (pressure: Fraction): Fraction =>
  (pressure * PEST_YIELD_LOSS_AT_FULL_PRESSURE.value) as Fraction
