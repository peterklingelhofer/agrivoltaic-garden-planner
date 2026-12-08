import { describe, expect, it } from 'bun:test'
import { HARVEST_S } from '../state/scene-effects'
import { advanceDrops, harvestScale } from './sceneMath'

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

  it('lets the drops fall and start over at the ceiling', () => {
    const drops = new Float32Array([1, 2.0, 3, 4, 0.1, 6])
    advanceDrops(drops, 0.5, 2.2)
    expect([...drops]).toEqual([1, 1.5, 3, 4, 0.1 - 0.5 + 2.2, 6].map((v) => Math.fround(v)))
  })
})
