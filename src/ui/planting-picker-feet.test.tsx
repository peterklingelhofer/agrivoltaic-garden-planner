import { beforeEach, describe, expect, it } from 'bun:test'
import { getAppState, resetAppStore, useAppStore } from '../state/store'
import { seedRankedStore } from '../state/testkit'
import type { CropRecommendation } from '../types/recommend'
import { SelectedBedPlanting } from './BedPanel'
import { mount } from './testkit'

/**
 * The depths a shallow bed is refused on are the grower's own, so they read in the unit the
 * design is kept in. In a file of its own, so it rests on no other test's imports
 */

beforeEach(async () => {
  localStorage.clear()
  resetAppStore()
  await seedRankedStore()
})

describe('a crop the soil is too shallow for, once feet are chosen', () => {
  it('gives the depths in feet in the list and under the press', async () => {
    const sets = getAppState().sets
    const bed = getAppState().plot?.beds[0]
    if (sets.status !== 'ready' || bed === undefined) throw new Error('nothing was ranked')
    const [set, ...others] = sets.value
    const [first, ...rest] = set?.ranked ?? []
    if (set === undefined || first === undefined) throw new Error('no bed was ranked')
    // a bed 0.1 m deep is under the floor, so the soil refuses the crop
    getAppState().upsertBed({
      ...bed,
      raisedHeightM: 0 as typeof bed.raisedHeightM,
      soil: { ...bed.soil, effectiveDepthM: 0.1 as typeof bed.soil.effectiveDepthM },
    })
    getAppState().setLengthUnit('ft')
    const refused = {
      ...first,
      outcome: {
        verdict: 'excluded',
        limiting: {
          stage: 'space-structure',
          cause: { kind: 'root-depth' },
          membership: 0,
          explanation: '',
        },
      },
    } as unknown as CropRecommendation
    useAppStore.setState({
      sets: { ...sets, value: [{ ...set, ranked: [refused, ...rest] }, ...others] },
    })
    const harness = await mount(<SelectedBedPlanting />)
    const said = 'this bed is 0.33 ft deep, under the 0.66 ft a bed needs'
    expect(harness.get(`item-bed-crop-${first.cropId}`).textContent).toContain(said)
    await harness.click(`item-bed-crop-${first.cropId}`)
    expect(harness.get('status-bed-planting').textContent).toContain(said)
    await harness.unmount()
  })
})
