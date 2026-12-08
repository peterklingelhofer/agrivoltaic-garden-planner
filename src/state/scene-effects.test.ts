import { beforeEach, describe, expect, it } from 'bun:test'
import { makeBed } from './defaults'
import { useSceneEffects } from './scene-effects'
import { bedId, cropId, plantingId } from '../types/ids'
import type { DayOfYear } from '../types/units'

const planting = {
  id: plantingId('bed-1:tomato:100'),
  bedId: bedId('bed-1'),
  cropId: cropId('tomato'),
  cultivarId: null,
  role: 'target-crop' as const,
  tier: 'herb-ground' as const,
  plantCount: 4,
  sowDay: 100 as DayOfYear,
  harvestStartDay: 160 as DayOfYear,
  harvestEndDay: 180 as DayOfYear,
}

beforeEach(() => {
  useSceneEffects.setState({ watering: [], sowings: [], harvests: [] })
})

describe('the moments the scene shows for the game', () => {
  it('keeps each watering and harvest from when it began until it is finished', () => {
    const bed = makeBed(1)
    const effects = useSceneEffects.getState()
    effects.water(bed.id, 1000)
    effects.harvest(bed.id, planting, false, 1200)
    const { watering, harvests } = useSceneEffects.getState()
    expect(watering).toHaveLength(1)
    expect(watering[0]?.startedAt).toBe(1000)
    expect(harvests[0]).toMatchObject({ bedId: bed.id, planting, kept: false, startedAt: 1200 })
    expect(watering[0]?.id).not.toBe(harvests[0]?.id)
    effects.finish(watering[0]?.id ?? -1)
    expect(useSceneEffects.getState().watering).toHaveLength(0)
    expect(useSceneEffects.getState().harvests).toHaveLength(1)
    effects.finish(harvests[0]?.id ?? -1)
    expect(useSceneEffects.getState().harvests).toHaveLength(0)
  })

  it('keeps a planting growing in from when it was sown until it is finished', () => {
    const bed = makeBed(1)
    const effects = useSceneEffects.getState()
    effects.plant(bed.id, planting.id, 900)
    effects.water(bed.id, 1000)
    const { sowings, watering } = useSceneEffects.getState()
    expect(sowings).toHaveLength(1)
    expect(sowings[0]).toMatchObject({ bedId: bed.id, plantingId: planting.id, startedAt: 900 })
    effects.finish(sowings[0]?.id ?? -1)
    expect(useSceneEffects.getState().sowings).toHaveLength(0)
    // the water given after it stands until its own moment has passed
    expect(useSceneEffects.getState().watering).toEqual(watering)
  })

  it('shows one harvest of a planting at a time', () => {
    const bed = makeBed(1)
    const effects = useSceneEffects.getState()
    effects.harvest(bed.id, planting, false, 1)
    effects.harvest(bed.id, planting, true, 2)
    const { harvests } = useSceneEffects.getState()
    expect(harvests).toHaveLength(1)
    expect(harvests[0]?.startedAt).toBe(2)
  })
})
