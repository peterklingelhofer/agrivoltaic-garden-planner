import type { ScoreWeights } from '../../sim/rust-agro'
import { rustRecommendConstants } from '../../sim/rust-agro'
import type { UnsourcedCited } from '../../types/cited'
import type { CropRecommendation } from '../../types/recommend'

/**
 * The ranking's weights, its score and its order are `crates/agv-agro/src/recommend/rank.rs`
 * (`default_weights`, `score`, `rank`), tested in `crates/agv-agro/tests/recommend_spec.rs`. What
 * stays here is what the browser reads without asking the core
 */
export type { ScoreWeights }

/**
 * The default weights as a plain value, because `scripts/bake-example-garden.mjs` hands them to the
 * ranking as a value, and a ranking that's handed none uses the Rust's own `default_weights`. A
 * design choice of this app with no study behind the numbers: light first, climate, soil, then
 * companion interaction, crowding and the grower's preference, summing to 1 (Decision Records 11
 * and 23). `src/sim/agro-constants.test.ts` holds it to the Rust's
 */
export const DEFAULT_WEIGHTS: ScoreWeights = {
  light: 0.35,
  climate: 0.25,
  soil: 0.15,
  interaction: 0.1,
  competition: 0.1,
  userPreference: 0.05,
}

/** The weights declared unsourced, so the choice shows on the sources step (`weights_claim`) */
export const weightsClaim = (): UnsourcedCited<ScoreWeights> =>
  rustRecommendConstants().weightsClaim

/**
 * A recommendation's total, with an excluded crop at -1, the key every sort of a ranking reads.
 * Kept here because the sorts that read it run thousands of times a pass, and its whole body is a
 * field read: crossing for it would send a whole recommendation each time (`score_of` in the crate)
 */
export const scoreOf = (recommendation: CropRecommendation): number =>
  recommendation.outcome.verdict === 'excluded' ? -1 : recommendation.outcome.score.total

/**
 * The order the verdicts sort in, as the Rust's `verdict_order` sorts them. An enumeration of the
 * app's own union, kept for the browser's own sorts of a ranking. The finder's test
 * ('ranks suited crops first, then limited ones, then unsuited ones') holds it to the Rust's order
 */
export const VERDICT_ORDER = { recommended: 0, marginal: 1, excluded: 2 } as const
