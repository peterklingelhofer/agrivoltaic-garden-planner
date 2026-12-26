import { beforeEach, describe, expect, it, mock } from 'bun:test'
import { bedLightFixture, siteFixture, tmyFixture } from '../recommend/testkit'
import type { SimulationResult } from '../sim/pipeline'
import { byMonth } from '../sim/units'
import type { Bed, Planting } from '../types/garden'
import type { DliRaster } from '../types/light'
import { makeArray, makeBed, makeHouse } from './defaults'
import { lightGeometryKey, lightIsStale } from './light-freshness'
import { degrees, meters } from '../types/units'
import { loading, ready } from './slices'
import { resetAppStore, useAppStore } from './store'
import { designScenarioFixture } from './testkit'

/**
 * What these hold the line on: a garden rearranged under a light field computed for the old
 * arrangement, with every surface presenting that field as current. The panel would move in the 3D
 * while the colors on the ground and the crop ranking stayed put, and the editor would say
 * `Simulation: ready` throughout
 */

// the run the store is handed back, from a worker client that casts nothing
let landed: SimulationResult | null = null
const actualWorkerClient = await import('../sim/worker/client')
mock.module('../sim/worker/client', () => ({
  ...actualWorkerClient,
  createSimClient: () => ({
    run: () => Promise.resolve(landed),
    cancelAll: () => {},
    terminate: () => {},
  }),
}))

beforeEach(() => resetAppStore())

const state = (): ReturnType<typeof useAppStore.getState> => useAppStore.getState()

/**
 * A planting, built as a literal because the real one comes out of `derivePlanting`, which needs a
 * catalog and a light field: all that matters here is that a bed HAS one more than it did, which
 * is what the key must ignore
 */
const aPlanting = (bedId: Bed['id']): Planting =>
  ({
    id: 'planting-test' as Planting['id'],
    bedId,
    cropId: 'tomato' as Planting['cropId'],
    cultivarId: null,
    role: 'target-crop',
    tier: 'mid-canopy',
    sowDay: 100 as Planting['sowDay'],
    harvestStartDay: 200 as Planting['harvestStartDay'],
    harvestEndDay: 240 as Planting['harvestEndDay'],
    plantCount: 4,
  }) satisfies Planting

// one cell over the whole garden, which is all a bed's light needs to be read off it
const oneCell = (): DliRaster => {
  const value = new Float32Array([10])
  const months = byMonth(() => value)
  return {
    grid: {
      extent: { minXM: meters(-50), minYM: meters(-50), maxXM: meters(50), maxYM: meters(50) },
      cellSizeM: meters(100),
      cols: 1,
      rows: 1,
    },
    skyViewFactor: value,
    annualUnderArrayMolM2Day: value,
    annualOpenSkyMolM2Day: value,
    monthlyUnderArrayMolM2Day: months,
    monthlyOpenSkyMolM2Day: months,
    windows: [],
    planes: [],
    quality: {} as DliRaster['quality'],
  }
}

/** Pretends a bake finished over whatever the plot currently is */
const bakeHappened = (): void => {
  const plot = state().plot
  expect(plot).not.toBeNull()
  useAppStore.setState((s) => ({
    ...s,
    raster: ready({ ...(s.raster.status === 'ready' ? s.raster.value : {}) } as never),
    lightGeometry: lightGeometryKey(plot!),
  }))
}

describe('the light geometry key', () => {
  it('moves when an array moves', () => {
    const plot = state().plot!
    const moved = {
      ...plot,
      arrays: [makeArray(1, { label: 'shifted' })],
    }
    expect(lightGeometryKey(moved)).not.toBe(lightGeometryKey(plot))
  })

  /**
   * The key spreads each array whole, so the height of a tracker's module plane above its axis is in
   * it with no field named. A tracker with none stored poses at the default for its module stack,
   * and storing that same height is another array to the key
   */
  it("moves when a tracker's module plane is raised or lowered", () => {
    const tracker = {
      mode: 'single-axis-horizontal-ns',
      axisTiltDeg: degrees(0),
      axisAzimuthDeg: degrees(180),
      maxRotationDeg: degrees(55),
      backtracking: true,
    } as const
    const plotWith = (panelsAboveAxisM?: number) => ({
      ...state().plot!,
      arrays: [
        makeArray(1, {
          tracker:
            panelsAboveAxisM === undefined
              ? tracker
              : { ...tracker, panelsAboveAxisM: meters(panelsAboveAxisM) },
        }),
      ],
    })
    const byStack = lightGeometryKey(plotWith())
    expect(lightGeometryKey(plotWith())).toBe(byStack)
    expect(lightGeometryKey(plotWith(0.35))).not.toBe(byStack)
    expect(lightGeometryKey(plotWith(0))).not.toBe(byStack)
    expect(lightGeometryKey(plotWith(0.35))).not.toBe(lightGeometryKey(plotWith(0.4)))
  })

  /**
   * Light falls on a bed's outline, and what is growing in it, what it's called and what its soil
   * and its water are is downstream of that answer. Planting a bed must not send a grower back to
   * the simulation, nor typing its pH throw away a precise light
   */
  it("doesn't move when a bed is renamed or its soil, its water or its height is set", () => {
    const plot = state().plot!
    const bed = plot.beds[0]!
    const described = {
      ...plot,
      beds: [
        {
          ...bed,
          label: 'Tomatoes',
          soil: { ...bed.soil, phUnits: 7.1 },
          irrigation: { ...bed.irrigation, method: 'sprinkler' as const },
          raisedHeightM: meters(bed.raisedHeightM + 0.3),
        },
        ...plot.beds.slice(1),
      ],
    }
    expect(lightGeometryKey(described)).toBe(lightGeometryKey(plot))
  })

  it("doesn't move when a bed gains a planting", () => {
    const plot = state().plot!
    const bed = plot.beds[0]!
    const planted = {
      ...plot,
      beds: [{ ...bed, plantings: [...bed.plantings, aPlanting(bed.id)] }, ...plot.beds.slice(1)],
    }
    expect(planted.beds[0]!.plantings.length).toBe(bed.plantings.length + 1)
    expect(lightGeometryKey(planted)).toBe(lightGeometryKey(plot))
  })

  /**
   * The ground's albedo is a term in the light that reaches the beds, not only in the generation:
   * `applyInterreflection` scales every cell by what the ground throws back at the module
   * underside and back down. A cover changed under a finished bake leaves a reading about a
   * garden that is no longer on screen, and it has to say so
   */
  it('moves when the ground cover changes, because the ground is part of the light', () => {
    const plot = state().plot!
    expect(plot.groundCover).not.toBe('straw-mulch')
    const mulched = { ...plot, groundCover: 'straw-mulch' as const }
    expect(lightGeometryKey(mulched)).not.toBe(lightGeometryKey(plot))
  })

  /** A house shades the bake the way a panel does, so its footprint is part of the key too */
  it('moves when a house is added', () => {
    const plot = state().plot!
    const withHouse = { ...plot, obstructions: [makeHouse(1, plot.boundary, 'south')] }
    expect(lightGeometryKey(withHouse)).not.toBe(lightGeometryKey(plot))
  })

  it('moves when a house moves', () => {
    const plot = state().plot!
    const south = { ...plot, obstructions: [makeHouse(1, plot.boundary, 'south')] }
    const north = { ...plot, obstructions: [makeHouse(1, plot.boundary, 'north')] }
    expect(lightGeometryKey(north)).not.toBe(lightGeometryKey(south))
  })
})

describe('whether the light on screen is about the garden on screen', () => {
  it("isn't stale before anything has been computed", () => {
    expect(lightIsStale(state())).toBe(false)
  })

  it("isn't stale straight after a bake", () => {
    bakeHappened()
    expect(lightIsStale(state())).toBe(false)
  })

  it('goes stale when an array is moved', () => {
    bakeHappened()
    const array = state().plot!.arrays[0]
    expect(array).toBeDefined()
    state().upsertArray({
      ...array!,
      geometry: {
        ...array!.geometry,
        rowAzimuthDeg: (array!.geometry.rowAzimuthDeg + 20) as never,
      },
    })
    expect(lightIsStale(state())).toBe(true)
  })

  it('goes stale when a bed is moved', () => {
    bakeHappened()
    state().upsertBed(makeBed(1, { footprint: makeBed(7).footprint }))
    expect(lightIsStale(state())).toBe(true)
  })

  /** A run the client remembers was cast with the beds at the heights they had then */
  it('lands a run with each bed as high as it stands now', async () => {
    const bed = state().plot!.beds[0]!
    landed = {
      raster: oneCell(),
      // the fixture's bed stands 0.35 m up
      bedLight: [bedLightFixture(bed.id, 0.1)],
      elapsedMs: 1,
      physics: 'rust',
    }
    useAppStore.setState({ site: ready(siteFixture()), weather: ready(tmyFixture()) })
    state().upsertBed({ ...bed, raisedHeightM: meters(0.6) })
    await state().runFinal()
    expect(state().bedLight.map((light) => light.raisedHeightM)).toEqual([meters(0.6)])
  })

  /** The whole point of excluding plantings from the key, asserted through the real action */
  it('stays fresh when a bed is planted', () => {
    bakeHappened()
    const bed = state().plot!.beds[0]!
    state().upsertBed({ ...bed, plantings: [...bed.plantings, aPlanting(bed.id)] })
    expect(state().plot!.beds[0]!.plantings.length).toBe(bed.plantings.length + 1)
    expect(lightIsStale(state())).toBe(false)
  })
})

/**
 * A crop's light is read from its bed's soil up, so each bed's light says how high that soil
 * stands. The number follows the plot whatever the raster on screen is doing
 */
describe("the soil height a bed's light carries", () => {
  const lightHeights = () => state().bedLight.map((light) => [light.bedId, light.raisedHeightM])
  const bedHeights = () => state().plot!.beds.map((bed) => [bed.id, bed.raisedHeightM])

  // the light on screen with a reading for every bed, as a finished check leaves it
  const litGarden = (): void => {
    const plot = state().plot!
    useAppStore.setState({
      raster: ready(oneCell()),
      bedLight: plot.beds.map((bed) => bedLightFixture(bed.id, 0.1)),
      lightGeometry: lightGeometryKey(plot),
    })
  }

  const raiseABed = (): void => {
    const bed = state().plot!.beds[0]!
    state().upsertBed({ ...bed, raisedHeightM: meters(1.2) })
  }

  it('goes back down when Plant every bed is undone', async () => {
    litGarden()
    useAppStore.setState({ site: ready(siteFixture()), autoRun: false })
    await state().plantEveryBed()
    raiseABed()
    expect(lightHeights()).toEqual(bedHeights())
    state().undoGeneration()
    expect(lightHeights()).toEqual(bedHeights())
  })

  it('follows a bed raised after a light check is canceled', () => {
    litGarden()
    // a new check is out over the same garden
    useAppStore.setState({ raster: loading() })
    state().cancel()
    raiseABed()
    expect(lightHeights()).toEqual(bedHeights())
  })

  it('follows a bed raised under a guided layout, which has no raster on screen', async () => {
    useAppStore.setState({ site: ready(siteFixture()), autoRun: false })
    await state().applyDesign(designScenarioFixture('balanced'))
    expect(state().raster.status).toBe('idle')
    raiseABed()
    expect(lightHeights()).toEqual(bedHeights())
  })

  it('follows a bed raised while the light is stale, once the panels are put back', () => {
    litGarden()
    const array = state().plot!.arrays[0]!
    const { geometry } = array
    const higher = meters(geometry.clearanceHeightM + 0.5)
    state().upsertArray({ ...array, geometry: { ...geometry, clearanceHeightM: higher } })
    expect(lightIsStale(state())).toBe(true)
    raiseABed()
    state().upsertArray(array)
    expect(lightIsStale(state())).toBe(false)
    expect(lightHeights()).toEqual(bedHeights())
  })

  it('leaves the bed light alone where an edit moves no soil', () => {
    litGarden()
    const before = state().bedLight
    const bed = state().plot!.beds[0]!
    state().upsertBed({ ...bed, label: 'Tomatoes' })
    expect(state().bedLight).toBe(before)
  })
})
