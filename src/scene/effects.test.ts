import { describe, expect, it } from 'bun:test'
import { HARVEST_S, PLANTING_S } from '../state/scene-effects'
import { driedBy } from './materials'
import {
  advanceDrops,
  harvestScale,
  plantingScale,
  soilColorOf,
  WETTED_SHARE,
  wettedBy,
} from './sceneMath'
import type { Rgb } from './textures'

describe('the moments the game shows', () => {
  it('lets the plants of a harvest go one after another, the last as the moment ends', () => {
    // four plants: the first goes at once, the last starts late enough to be gone at the end
    expect(harvestScale(0, 4, 0, false)).toBe(1)
    expect(harvestScale(0, 4, 0.175, false)).toBeCloseTo(0.5, 9)
    expect(harvestScale(0, 4, 0.35, false)).toBe(0)
    expect(harvestScale(3, 4, 0.35, false)).toBe(1)
    expect(harvestScale(3, 4, HARVEST_S, false)).toBe(0)
    expect(harvestScale(1, 4, HARVEST_S, false)).toBe(0)
    // one plant alone goes at once
    expect(harvestScale(0, 1, 0.35, false)).toBe(0)
  })

  it('dips a plant that stands on and brings it back whole', () => {
    expect(harvestScale(0, 2, 0, true)).toBe(1)
    expect(harvestScale(0, 2, 0.175, true)).toBeCloseTo(0.8, 9)
    expect(harvestScale(0, 2, 0.35, true)).toBeCloseTo(1, 9)
    expect(harvestScale(1, 2, HARVEST_S, true)).toBeCloseTo(1, 9)
  })

  it('grows the plants of a planting in one after another, the last whole as the moment ends', () => {
    // three plants: the first comes up at once, the last starts late enough to be whole at the end
    expect(plantingScale(0, 3, 0)).toBe(0)
    expect(plantingScale(0, 3, 0.175)).toBeCloseTo(0.5, 9)
    expect(plantingScale(0, 3, 0.35)).toBe(1)
    expect(plantingScale(2, 3, 0.35)).toBe(0)
    expect(plantingScale(2, 3, PLANTING_S)).toBeCloseTo(1, 9)
    expect(plantingScale(1, 3, PLANTING_S)).toBeCloseTo(1, 9)
    // one plant alone comes up at once
    expect(plantingScale(0, 1, 0.35)).toBe(1)
    // and a plant only grows, never past its drawn size
    const grown = Array.from({ length: 41 }, (_, step) => plantingScale(1, 3, step / 40))
    expect(grown.every((scale, step) => scale >= (grown[step - 1] ?? 0))).toBe(true)
    expect(Math.max(...grown)).toBeCloseTo(1, 9)
  })

  it('lets the drops fall and start over at the ceiling', () => {
    const drops = new Float32Array([1, 2.0, 3, 4, 0.1, 6])
    advanceDrops(drops, 0.5, 2.2)
    expect([...drops]).toEqual([1, 1.5, 3, 4, 0.1 - 0.5 + 2.2, 6].map((v) => Math.fround(v)))
  })
})

describe("the game's look of a bed's soil", () => {
  const soil: Rgb = [0.2, 0.15, 0.1]
  const plain = { wet: false, thirsty: false, ripe: false }

  it('darkens wet soil by one cut to every channel, so its hue holds', () => {
    const [r, g, b] = wettedBy(soil)
    expect(r).toBeCloseTo(0.2 * WETTED_SHARE, 12)
    expect(r).toBeLessThan(soil[0])
    expect(r / g).toBeCloseTo(0.2 / 0.15, 12)
    expect(g / b).toBeCloseTo(0.15 / 0.1, 12)
  })

  it("wins over the last season's thirst wherever the game gave the bed one", () => {
    // no look: the planner's own reading of the last season
    expect(soilColorOf(soil, 0.4, undefined)).toEqual(driedBy(soil, 0.4))
    // a look: the season's thirst is set aside
    expect(soilColorOf(soil, 0.4, plain)).toEqual(soil)
    expect(soilColorOf(soil, 0.4, { ...plain, wet: true })).toEqual(wettedBy(soil))
    expect(soilColorOf(soil, 0, { ...plain, thirsty: true })).toEqual(driedBy(soil, 1))
    // thirsty and rained on is drawn thirsty, the rules' word for the bed
    expect(soilColorOf(soil, 0, { ...plain, wet: true, thirsty: true })).toEqual(driedBy(soil, 1))
    // a ripe crop says nothing about the soil
    expect(soilColorOf(soil, 0.4, { ...plain, ripe: true })).toEqual(soil)
  })
})
