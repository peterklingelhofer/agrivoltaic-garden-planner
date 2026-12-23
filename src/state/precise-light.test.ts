import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test'
import { vi } from '../../test/vi'
import { bedLightFixture, siteFixture, tmyFixture } from '../recommend/testkit'
import type { AccumulationProgress } from '../sim/backend'
import { FINAL_OPTIONS, preciseOptionsFor, type SimulationResult } from '../sim/pipeline'
import type { GardenPlot, Planting } from '../types/garden'
import type { CropId, PlantingId } from '../types/ids'
import type { DliRaster } from '../types/light'
import { type DayOfYear, meters } from '../types/units'
import { lightGeometryKey, lightIsStale, preciseIsOffered } from './light-freshness'
import { STORAGE_KEY, WRITE_DELAY_MS } from './persist'
import { idle, loading, ready } from './slices'

/** One run the store asked the worker client for, landed or failed by the test */
interface Bake {
  readonly options: unknown
  progress(report: AccumulationProgress): void
  land(result: SimulationResult): void
  fail(message: string): void
}

const bakes: Bake[] = []
const cancelAll = vi.fn()
const createSimClient = vi.fn()
const client = {
  run: (
    _site: unknown,
    _plot: unknown,
    _weather: unknown,
    options: unknown,
    onProgress: (report: AccumulationProgress) => void,
  ): Promise<SimulationResult> =>
    new Promise((resolve, reject) => {
      bakes.push({
        options,
        progress: onProgress,
        land: resolve,
        fail: (message) => reject(new Error(message)),
      })
    }),
  cancelAll,
  terminate: () => undefined,
}

/* captured before the mock is installed, so the spread carries the real module */
const actualWorkerClient = await import('../sim/worker/client')
mock.module('../sim/worker/client', () => ({ ...actualWorkerClient, createSimClient }))

const { getAppState, resetAppStore, useAppStore } = await import('./store')

beforeEach(() => {
  localStorage.clear()
  bakes.length = 0
  cancelAll.mockReset()
  createSimClient.mockReset()
  createSimClient.mockReturnValue(client)
  resetAppStore()
})

afterEach(() => {
  vi.useRealTimers()
})

/** A raster as far as the store and the offer read it: its suns an hour tell which check it's from */
const rasterOf = (substepsPerHour: number): DliRaster =>
  ({ quality: { substepsPerHour, subdivision: 'reinhart-mf4' } }) as unknown as DliRaster

/** The starting garden under a current light from the light check */
const litGarden = (): GardenPlot => {
  const plot = getAppState().plot
  if (plot === null) throw new Error('no plot')
  useAppStore.setState({
    site: ready(siteFixture()),
    weather: ready(tmyFixture()),
    raster: ready(rasterOf(FINAL_OPTIONS.substepsPerHour)),
    bedLight: plot.beds.map((bed) => bedLightFixture(bed.id, 0.1)),
    lightGeometry: lightGeometryKey(plot),
    options: { ...FINAL_OPTIONS, backend: 'webgl2-shadowmap' },
  })
  return plot
}

const preciseResult = (plot: GardenPlot): SimulationResult => ({
  raster: rasterOf(12),
  bedLight: plot.beds.map((bed) => bedLightFixture(bed.id, 0.2)),
  elapsedMs: 1,
  physics: 'rust-wasm' as never,
})

const REPORT: AccumulationProgress = { passesDone: 1, passesTotal: 4, elapsedMs: 10 }

/** An edit that moves a shadow: the first bed half a meter east */
const moveABed = (): void => {
  const bed = getAppState().plot?.beds[0]
  if (bed === undefined) throw new Error('no bed')
  const exterior = bed.footprint.exterior.map((point) => ({
    ...point,
    xM: meters(point.xM + 0.5),
  }))
  getAppState().upsertBed({ ...bed, footprint: { ...bed.footprint, exterior } })
}

/** Everything on screen that a precise check which didn't land must leave alone */
const lightOnScreen = (): readonly unknown[] => {
  const state = getAppState()
  return [state.raster, state.bedLight, state.compliance, state.options, state.lightGeometry]
}

const expectUnchanged = (before: readonly unknown[]): void => {
  for (const [index, value] of lightOnScreen().entries()) expect(value).toBe(before[index])
}

const shownRaster = (): DliRaster | null => {
  const { raster } = getAppState()
  return raster.status === 'ready' ? raster.value : null
}

describe('the precise check', () => {
  it('keeps the light on screen until it lands, then shows its own', async () => {
    const plot = litGarden()
    const before = lightOnScreen()
    const checking = getAppState().runPrecise()
    expect(bakes[0]?.options).toEqual({
      ...preciseOptionsFor(plot.arrays),
      backend: 'webgl2-shadowmap',
    })
    bakes[0]?.progress(REPORT)
    expect(getAppState().precise).toEqual({ status: 'running', progress: REPORT })
    expectUnchanged(before)

    // another backend picked while it runs stays picked, and the options stay the light check's
    getAppState().setOptions({ backend: 'webgpu-raycast' })
    const result = preciseResult(plot)
    bakes[0]?.land(result)
    await checking
    expect(shownRaster()).toBe(result.raster)
    expect(getAppState().bedLight).toEqual(result.bedLight)
    expect(getAppState().options).toEqual({ ...FINAL_OPTIONS, backend: 'webgpu-raycast' })
    expect(getAppState().precise).toEqual({ status: 'idle' })
  })

  it('runs on through a planting, which moves no shadow', async () => {
    const plot = litGarden()
    const checking = getAppState().runPrecise()
    const bed = plot.beds[0]
    if (bed === undefined) throw new Error('no bed')
    const planting: Planting = {
      id: 'kale' as PlantingId,
      bedId: bed.id,
      cropId: 'kale' as CropId,
      cultivarId: null,
      role: 'target-crop',
      tier: 'herb-ground',
      sowDay: 100 as DayOfYear,
      harvestStartDay: 160 as DayOfYear,
      harvestEndDay: 200 as DayOfYear,
      plantCount: 1,
    }
    getAppState().addPlanting(planting)
    expect(getAppState().plot).not.toBe(plot)
    bakes[0]?.progress(REPORT)
    expect(cancelAll).not.toHaveBeenCalled()

    const result = preciseResult(plot)
    bakes[0]?.land(result)
    await checking
    expect(shownRaster()).toBe(result.raster)
  })

  it('runs on through a bed described, and its light outlives the undo of a planting', async () => {
    const plot = litGarden()
    const checking = getAppState().runPrecise()
    const bed = plot.beds[0]
    if (bed === undefined) throw new Error('no bed')
    getAppState().upsertBed({ ...bed, label: 'Tomatoes', soil: { ...bed.soil, phUnits: 7.1 } })
    bakes[0]?.progress(REPORT)
    expect(cancelAll).not.toHaveBeenCalled()
    bakes[0]?.land(preciseResult(plot))
    await checking
    expect(lightIsStale(getAppState())).toBe(false)

    const before = lightOnScreen()
    useAppStore.setState({ generationUndo: plot })
    getAppState().undoGeneration()
    expect(getAppState().plot).toBe(plot)
    expectUnchanged(before)
    expect(lightIsStale(getAppState())).toBe(false)
  })

  it('leaves the light and its stamp as they were when canceled', async () => {
    const plot = litGarden()
    const checking = getAppState().runPrecise()
    // an edit the run hasn't heard of yet: a cancel that stamped the light would call it current
    moveABed()
    const before = lightOnScreen()
    getAppState().cancel()
    expect(cancelAll).toHaveBeenCalledTimes(1)
    expect(getAppState().precise).toEqual({ status: 'idle' })
    bakes[0]?.land(preciseResult(plot))
    await checking
    expectUnchanged(before)
  })

  it('stops at its next report once the garden it was run over has changed', async () => {
    const plot = litGarden()
    const before = lightOnScreen()
    const checking = getAppState().runPrecise()
    moveABed()
    bakes[0]?.progress(REPORT)
    expect(cancelAll).toHaveBeenCalledTimes(1)
    expect(getAppState().precise).toEqual({ status: 'idle' })
    bakes[0]?.land(preciseResult(plot))
    await checking
    expectUnchanged(before)
  })

  it('drops a result for a garden that changed after the last report', async () => {
    const plot = litGarden()
    const before = lightOnScreen()
    const checking = getAppState().runPrecise()
    moveABed()
    bakes[0]?.land(preciseResult(plot))
    await checking
    expectUnchanged(before)
    expect(getAppState().precise).toEqual({ status: 'idle' })
  })

  it('ends when the design is forgotten, though the fresh garden casts the same shadows', async () => {
    // ahead of the first edit, so the autosave's timer is one the test can run
    vi.useFakeTimers()
    const plot = litGarden()
    const checking = getAppState().runPrecise()
    getAppState().clearDesign()
    expect(cancelAll).toHaveBeenCalledTimes(1)
    bakes[0]?.progress(REPORT)
    bakes[0]?.land(preciseResult(plot))
    await checking
    expect(getAppState().precise).toEqual({ status: 'idle' })
    expect(getAppState().raster.status).toBe('idle')
    // and ending the run saved nothing of the forgotten design
    vi.advanceTimersByTime(WRITE_DELAY_MS)
    expect(localStorage.getItem(STORAGE_KEY)).toBeNull()
  })

  it('leaves the light as it was after an error, and keeps what stopped it', async () => {
    litGarden()
    const before = lightOnScreen()
    const checking = getAppState().runPrecise()
    bakes[0]?.fail('out of memory')
    await checking
    expect(getAppState().precise).toEqual({ status: 'error', message: 'out of memory' })
    expectUnchanged(before)
  })

  it("is an error where there's no worker client to run it", async () => {
    litGarden()
    createSimClient.mockImplementation(() => {
      throw new Error('no worker here')
    })
    await getAppState().runPrecise()
    expect(getAppState().precise).toEqual({
      status: 'error',
      message: 'simulation unavailable: no worker here',
    })
  })

  it('ends when a light check starts, and never lands over it', async () => {
    const plot = litGarden()
    const checking = getAppState().runPrecise()
    const light = getAppState().runFinal()
    expect(getAppState().precise).toEqual({ status: 'idle' })
    bakes[0]?.land(preciseResult(plot))
    await checking
    expect(getAppState().raster.status).toBe('loading')
    bakes[1]?.land({ ...preciseResult(plot), raster: rasterOf(FINAL_OPTIONS.substepsPerHour) })
    await light
    expect(getAppState().raster.status).toBe('ready')
  })
})

describe('when the precise check is offered', () => {
  it('is offered over a current light from the light check, and again after an error', () => {
    litGarden()
    expect(preciseIsOffered(getAppState())).toBe(true)
    useAppStore.setState({ precise: { status: 'error', message: 'out of memory' } })
    expect(preciseIsOffered(getAppState())).toBe(true)
  })

  it.each([
    ['on the CPU reference', () => getAppState().setOptions({ backend: 'cpu-reference' })],
    ['over a stale light', moveABed],
    ['over a precise light', () => useAppStore.setState({ raster: ready(rasterOf(12)) })],
    [
      'during a layout search',
      () =>
        useAppStore.setState({
          onboarding: { ...getAppState().onboarding, designs: loading() },
        }),
    ],
    [
      'while one is running',
      () => useAppStore.setState({ precise: { status: 'running', progress: null } }),
    ],
    ['with no site', () => useAppStore.setState({ site: idle() })],
    ['with no weather', () => useAppStore.setState({ weather: idle() })],
  ])("isn't offered or started %s", async (_when, arrange) => {
    litGarden()
    arrange()
    expect(preciseIsOffered(getAppState())).toBe(false)
    await getAppState().runPrecise()
    expect(bakes).toHaveLength(0)
  })
})
