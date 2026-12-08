/**
 * The Laub et al. 2022 shade response, under the names the app's callers have always used.
 *
 * Each body is one call into the Rust core: `crates/agv-agro/src/shade_response.rs`, reached
 * through `src/sim/rust-agro.ts`, is the one implementation. A curve crosses as its group and
 * note, and the Rust rebuilds the same Table S2 curve from them. The fixed values are functions,
 * because a module-scope constant is read when the module loads, before the core is installed
 */

import {
  rustEstimateYield,
  rustLandEquivalentRatio,
  rustLandEquivalentRatioIntervals,
  rustLaubCentralRelativeYield,
  rustLaubRelativeYield,
  rustYieldConstants,
} from '../sim/rust-agro'
import type { LerIntervals } from '../sim/rust-agro'
import type { Banded, LandEquivalentRatio } from '../types/band'
import type { UnsourcedCited } from '../types/cited'
import type { LaubCurve } from '../types/crop'
import type { BedId, CropId } from '../types/ids'
import type { YieldCaveat, YieldEstimate } from '../types/recommend'
import type { Fraction } from '../types/units'

/**
 * The allowance is this app's own, from Decision Record 7's one line. Declared so it reaches the
 * sources step's ledger beside the crowding penalty it sits next to in every band
 * (Decision Record 23)
 */
export const seasonalParClaim = (): UnsourcedCited<Fraction> =>
  rustYieldConstants().seasonalParClaim

/**
 * Season-cumulative RSR to a banded relative yield through the crop group's own
 * Laub et al. 2022 curve. Never a scalar, and this band alone is the crop-response
 * term (Decision Record 7). `estimateYield` adds the other terms and names whichever
 * moves the band most
 */
export const laubRelativeYield = (
  curve: LaubCurve,
  rsr: Fraction,
  waterLimited: boolean,
): Banded<Fraction> => rustLaubRelativeYield(curve, rsr, waterLimited)

export const laubCentralRelativeYield = (
  curve: LaubCurve,
  rsr: Fraction,
  waterLimited: boolean,
): number => rustLaubCentralRelativeYield(curve, rsr, waterLimited)

/** Groups with two to four studies carry a far weaker evidence base */
export const weakEvidenceStudyCount = (): number => rustYieldConstants().weakEvidenceStudyCount

export const estimateYield = (
  cropId: CropId,
  bedId: BedId,
  curve: LaubCurve,
  rsr: Fraction,
  crowdingPenalty: Fraction,
  waterLimited: boolean,
  caveats: readonly YieldCaveat[],
): YieldEstimate =>
  rustEstimateYield(cropId, bedId, curve, rsr, crowdingPenalty, waterLimited, caveats)

/**
 * Agrivoltaic LER after Dupraz et al. 2011: the crop partial ratios plus the
 * electricity term. A total above 1 means the shared land as a whole out-produces
 * the sole uses.
 *
 * Every partial names its own denominator. Crops are measured against the same
 * crop unshaded on the same land, which is what the Laub curve returns at RSR 0.
 * Electricity is measured against the sole-use PV plant stated verbatim by
 * `REFERENCE_DEFINITION` in `src/sim/pv/ler.ts`, and that definition travels
 * with the report because the ratio is meaningless without it
 */
export const landEquivalentRatio = (
  estimates: readonly YieldEstimate[],
  energyRatio: Banded<Fraction>,
): LandEquivalentRatio => rustLandEquivalentRatio(estimates, energyRatio)

/**
 * `landEquivalentRatio`'s total and electricity intervals and nothing else, from the same Rust
 * sums. Only each estimate's bounds cross, so the suggester can rank thousands of combinations by
 * the two and ask for the full ratio only for the cards it shows
 */
export const landEquivalentRatioIntervals = (
  estimates: readonly YieldEstimate[],
  energyRatio: Banded<Fraction>,
): LerIntervals =>
  rustLandEquivalentRatioIntervals(
    estimates.map((estimate) => estimate.relativeYield.interval),
    energyRatio.interval,
  )
