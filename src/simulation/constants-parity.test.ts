import { describe, expect, it } from 'bun:test'
import { CHILL_CEILING_C } from '../data/agronomy'
import { DEFAULT_WEIGHTS } from '../recommend/stages/rank'
import { SURROUNDINGS_SHADE } from '../recommend/surroundings'
import { rustCoachFormats, rustRecommendConstants, rustSeasonConstants } from '../sim/rust-agro'
import { approxKwh, approxPercent, nearestFivePercent, OUTCOME_LABEL, percent } from './coach'
import { PEST_YIELD_LOSS_AT_FULL_PRESSURE } from './pests'
import { YEAR_CHOICES } from './year'

/**
 * The crop-science values the browser keeps a copy of, each held to the Rust's own.
 *
 * Every other constant is read from the crop-science core once per installed core. These few are
 * read before that core lands, or by a script that takes them as values: the default weights the
 * example garden's bake hands the ranking, the surroundings' shares the surroundings step builds
 * its help line from as its module loads, the year choices a saved design is checked against while
 * it loads, and the outcome labels and number words the scene's hover says over a saved season.
 * Two more live in data the TypeScript still reads: the chill ceiling the chill count stops at, and
 * the pest scale the seasons panel words a pest share with. So each stays a plain TypeScript value
 * and this holds it equal to the Rust, and the verdict order is held by the finder's own test of
 * the Rust's order
 */
describe('the browser copies of the crop science', () => {
  it('weighs the ranking as the Rust does by default', () => {
    expect(DEFAULT_WEIGHTS).toEqual(rustRecommendConstants().defaultWeights)
  })

  it("takes each surroundings answer's share as the Rust does", () => {
    expect(SURROUNDINGS_SHADE).toEqual(rustRecommendConstants().surroundingsClaim.value)
  })

  it('offers the year choices the Rust does, in its order', () => {
    expect(YEAR_CHOICES).toEqual(rustSeasonConstants().yearChoices)
  })

  it('says each outcome in the words the Rust does', () => {
    expect(OUTCOME_LABEL).toEqual(rustSeasonConstants().outcomeLabel)
  })

  it("counts chill to the climate gate's ceiling and prices pests on the season's scale", () => {
    expect(CHILL_CEILING_C).toBe(rustRecommendConstants().chillCeilingC)
    expect(PEST_YIELD_LOSS_AT_FULL_PRESSURE).toEqual(
      rustSeasonConstants().pestYieldLossAtFullPressure,
    )
  })

  /**
   * Every share from 0 to 150 percent in steps of a twentieth of a percent, which crosses each
   * rounding edge of the nearest five, and kilowatt-hours across seven decades, which cross each
   * edge of two figures, and the figures the panels have printed
   */
  it('says a share and a year of electricity in the words the Rust does', () => {
    const shares = Array.from({ length: 3001 }, (_unused, step) => step / 2000)
    const energies = [
      ...Array.from({ length: 1401 }, (_unused, step) => 10 ** (step / 200)),
      0,
      0.4,
      985,
      994.9,
      995,
      4120,
      37_850,
      9_999.5,
      2_893.19,
    ]
    const values = [...shares, ...energies]
    const rust = rustCoachFormats(values)
    const browser = values.map((value) => ({
      percent: percent(value),
      approxPercent: approxPercent(value),
      nearestFivePercent: nearestFivePercent(value),
      approxKwh: approxKwh(value),
    }))
    const apart = browser.flatMap((words, index) =>
      JSON.stringify(words) === JSON.stringify(rust[index])
        ? []
        : [{ value: values[index], browser: words, rust: rust[index] }],
    )
    expect(apart).toEqual([])
    expect(rust).toHaveLength(values.length)
  })
})
