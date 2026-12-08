import type { RuleId } from '../types/ids'
import type { PlantingOutcome, SeasonReport } from '../types/simulation'
import type { Fraction } from '../types/units'

// whether a folklore claim is true in a garden and the measured size it borrows are the season's,
// `hidden_truth` and `measured_effect_like` in crates/agv-agro/src/simulation/evidence.rs. The
// draw stays here too, because the store draws a garden's seed and a random year with it before
// the season runs

/**
 * A seeded draw in [0, 1) from three integers, so a garden replays exactly and a trial can't be
 * re-rolled by asking again. xorshift over a linear mix: nothing here needs to be better than
 * uniform and stable
 */
export const unit = (a: number, b: number, c: number): number => {
  let x =
    (Math.imul(a, 374_761_393) + Math.imul(b, 668_265_263) + Math.imul(c, 2_246_822_519)) >>> 0
  x ^= x >>> 13
  x = Math.imul(x, 1_274_126_177) >>> 0
  x ^= x >>> 16
  return (x >>> 0) / 0x1_0000_0000
}

/** A stable integer for a string, so a rule or a planting can take part in a draw */
export const codeOf = (text: string): number => {
  let code = 0
  for (let index = 0; index < text.length; index += 1) {
    code = (Math.imul(code, 31) + text.charCodeAt(index)) | 0
  }
  return code
}

/**
 * Seasons of a trial before the literature is offered. Three, because a season is a year here
 * and the point is that a grower can't tell a hypothesis from the weather in one. It's a rule
 * of the mode, a whole count of seasons chosen on purpose
 */
export const TRIALS_TO_REVEAL = 3

/**
 * The two sides of a trial: the harvested plantings that ran a rule, and the harvested plantings
 * of the SAME seasons that didn't
 */
export interface TrialComparison {
  readonly triedMean: Fraction
  readonly triedPlantings: number
  /** Zero where every harvested planting of those seasons ran the rule, and the mean is then 0 */
  readonly withoutMean: Fraction
  readonly withoutPlantings: number
}

const meanRealized = (outcomes: readonly PlantingOutcome[]): Fraction =>
  (outcomes.length === 0
    ? 0
    : outcomes.reduce((total, outcome) => total + outcome.realized, 0) /
      outcomes.length) as Fraction

/**
 * What a trial has to compare itself against, read back off the seasons already run.
 *
 * Every planting a rule concerns runs it, so "the beds trying it made 65% of a full crop" is the
 * whole garden's number with nothing beside it unless a control group is built from the same
 * seasons. Where some beds didn't run it, `PlantingOutcome.tried` says which, and that is the
 * comparison. Where all of them did, saying so is the lesson, and an empty control group is
 * counted as zero.
 *
 * Harvested on both sides, because `tried` is only ever set on a harvested outcome and a frosted
 * or refused bed on the control side would be answering a different question. Only the seasons
 * that ran the rule count, because the whole reason to compare inside one garden is that both
 * sides stood in the same weather. Null where no season on record ran it at all, which leaves the
 * row with nothing to add
 */
export const trialComparison = (
  reports: readonly SeasonReport[],
  ruleId: RuleId,
): TrialComparison | null => {
  const ran = (outcome: PlantingOutcome): boolean => outcome.tried.includes(ruleId)
  const harvested = reports
    .map((report) => report.outcomes.filter((outcome) => outcome.kind === 'harvested'))
    .filter((outcomes) => outcomes.some(ran))
    .flat()
  if (harvested.length === 0) return null
  const tried = harvested.filter(ran)
  const without = harvested.filter((outcome) => !ran(outcome))
  return {
    triedMean: meanRealized(tried),
    triedPlantings: tried.length,
    withoutMean: meanRealized(without),
    withoutPlantings: without.length,
  }
}
