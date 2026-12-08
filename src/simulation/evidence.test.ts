import { describe, expect, it } from 'bun:test'
import { siteFixture, tmyFixture } from '../recommend/testkit'
import type { BedId, CropId, PlantingId, RuleId } from '../types/ids'
import type { OutcomeKind, PlantingOutcome, SeasonReport } from '../types/simulation'
import type { Fraction } from '../types/units'
import { codeOf, trialComparison, TRIALS_TO_REVEAL, unit } from './evidence'
import { typicalYear } from './year'

// whether a claim is true in a garden and the size it borrows are the Rust's, tested in
// crates/agv-agro/tests/simulation_spec.rs with the three cases this file held for them

describe("a claim the evidence can't settle", () => {
  it('draws in [0, 1) and replays exactly', () => {
    for (let index = 0; index < 500; index += 1) {
      const value = unit(index, 3, 7)
      expect(value).toBeGreaterThanOrEqual(0)
      expect(value).toBeLessThan(1)
      expect(unit(index, 3, 7)).toBe(value)
    }
    expect(codeOf('marigold-interplanted-nematode')).toBe(codeOf('marigold-interplanted-nematode'))
    expect(codeOf('a')).not.toBe(codeOf('b'))
  })

  it('asks for whole seasons before it hands over the literature', () => {
    expect(Number.isInteger(TRIALS_TO_REVEAL)).toBe(true)
    expect(TRIALS_TO_REVEAL).toBeGreaterThan(1)
  })
})

const outcome = (
  name: string,
  kind: OutcomeKind,
  realized: number,
  tried: readonly string[],
): PlantingOutcome => ({
  bedId: name as BedId,
  plantingId: name as PlantingId,
  cropId: 'carrot' as CropId,
  kind,
  band: null,
  realized: realized as Fraction,
  pestPressure: 0 as Fraction,
  droughtPenalty: 0 as Fraction,
  companions: [],
  tried: tried as readonly RuleId[],
  explanation: '',
})

const year = typicalYear(siteFixture(), tmyFixture()).summary

const report = (season: number, outcomes: readonly PlantingOutcome[]): SeasonReport => ({
  season,
  year,
  outcomes,
  harvestIndex: null,
  energyKwh: null,
  energyShare: null,
  advice: { id: 'status', text: '', bedId: null },
})

const RULE = 'carrots-love-tomatoes' as RuleId

describe('what a trial has to compare itself against', () => {
  it("reads the beds that didn't run the rule off the same seasons, and leaves the dead out", () => {
    const comparison = trialComparison(
      [
        report(1, [
          outcome('a', 'harvested', 0.8, [RULE]),
          outcome('b', 'harvested', 0.6, [RULE]),
          outcome('c', 'harvested', 0.4, []),
          // a frosted bed never tried anything, and counting its zero against the claim would
          // be answering a different question
          outcome('d', 'frosted', 0, []),
          outcome('e', 'refused', 0, []),
        ]),
        // a season nobody ran it in is a different year's weather, so it's not the comparison
        report(2, [outcome('f', 'harvested', 0.1, [])]),
      ],
      RULE,
    )
    expect(comparison).toEqual({
      triedMean: 0.7,
      triedPlantings: 2,
      withoutMean: 0.4,
      withoutPlantings: 1,
    })
  })

  it('says a garden left no bed out, and pretends to no comparison', () => {
    const comparison = trialComparison(
      [report(1, [outcome('a', 'harvested', 0.5, [RULE]), outcome('b', 'harvested', 0.7, [RULE])])],
      RULE,
    )
    expect(comparison).toMatchObject({ triedPlantings: 2, withoutPlantings: 0 })
    expect(comparison?.triedMean).toBeCloseTo(0.6, 10)
  })

  it('has nothing to say where no season on record ran the rule', () => {
    expect(trialComparison([], RULE)).toBeNull()
    expect(trialComparison([report(1, [outcome('a', 'harvested', 0.5, [])])], RULE)).toBeNull()
    // tried is only ever set on a harvested outcome, and a stored one that says otherwise isn't
    // a season anybody ran it in
    expect(trialComparison([report(1, [outcome('a', 'frosted', 0, [RULE])])], RULE)).toBeNull()
  })
})
