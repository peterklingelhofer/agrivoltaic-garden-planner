import { describe, expect, it, mock } from 'bun:test'
import { banded, interval } from '../types/band'
import type { GardenPlot, Obstruction, Tree } from '../types/garden'
import type { Polygon2D } from '../types/geo'
import { arrayId, bedId, obstructionId, plotId, siteId } from '../types/ids'
import { DEFAULT_GROUND_COVER } from '../types/ground'
import type { DliRaster } from '../types/light'
import type { PvArray } from '../types/pv'
import type { Site } from '../types/site'
import type {
  Celsius,
  Degrees,
  DegreesLatitude,
  DegreesLongitude,
  EpochMillis,
  Fraction,
  KilowattsAc,
  KilowattsDc,
  Meters,
  Millimeters,
  MillimetersPerYear,
  SquareMeters,
  WattsPeak,
} from '../types/units'
import type { TmySeries } from '../types/weather'
import { cellSharesInPolygon } from './aggregate'
import type { AccumulationRequest, SkyMatrixBackend } from './backend'
import { checkMassachusettsSmart } from './compliance'
import { resolveWeather } from './decomposition'
import { at } from './math'
import { leafOnMonthsFor } from './obstruction'
import { FINAL_OPTIONS, preciseOptionsFor, runSimulation } from './pipeline'
import { monthlyRsrRaster } from './raster'
import { groupSkyHours } from './sky-poses'
import { skyHoursOf } from './skydome'
import { irradianceInstants, observerFor, solarPositionSeries } from './solar'
import { recordCoreCalls, sameInstants } from './testkit'
import { monthValue } from './units'
import { simCacheKey } from './worker/client'

/*
  The one place the peak hour's pose is stamped is the panels `panelSnapshot` returns, so a call through
  the module is the way to see which instant a bake chose. The wrapper forwards to the real one, and is
  copied into a fresh object before it goes in, as `recommend/design-runner.test.ts` does
*/
const actualGeometry = { ...(await import('./geometry')) }
const posedAt: number[] = []
// how many panels each pose the bake asks for holds
const panelCounts: number[] = []
// while set, these arrays are posed in place of the ones the bake hands over to be cast
let castInstead: readonly PvArray[] | null = null
mock.module('./geometry', () => ({
  ...actualGeometry,
  panelSnapshot: (...args: Parameters<typeof actualGeometry.panelSnapshot>) => {
    posedAt.push(args[1])
    const [arrays, ...rest] = args
    const snapshot = actualGeometry.panelSnapshot(castInstead ?? arrays, ...rest)
    panelCounts.push(snapshot.panels.length)
    return snapshot
  },
}))

const actualCpu = { ...(await import('./cpu')) }
// what the last bake handed the CPU reference, with the poses the panels had taken by then
let handed: { request: AccumulationRequest; posedBefore: number } | null = null
let disposed = 0
mock.module('./cpu', () => ({
  ...actualCpu,
  createCpuReferenceBackend: (): SkyMatrixBackend => {
    const backend = actualCpu.createCpuReferenceBackend()
    return {
      ...backend,
      accumulate: (request, onProgress) => {
        handed = { request, posedBefore: posedAt.length }
        return backend.accumulate(request, onProgress)
      },
      dispose: () => {
        disposed += 1
      },
    }
  },
}))

// the cells of a raster at least half inside a footprint
const cellsInside = (raster: DliRaster, footprint: Polygon2D): number[] => {
  const { indices, shares } = cellSharesInPolygon(raster, footprint)
  return Array.from(indices).filter((_, i) => at(shares, i) >= 0.5)
}

const HOURS = 8760

// synthetic clear-sky-ish TMY: the pipeline only needs a well-formed 8760 h series
const weather = (): TmySeries => {
  const utcMillis = new Float64Array(HOURS)
  const ghiWM2 = new Float32Array(HOURS)
  const dniWM2 = new Float32Array(HOURS)
  const dhiWM2 = new Float32Array(HOURS)
  const start = Date.UTC(2021, 0, 1)
  for (let i = 0; i < HOURS; i += 1) {
    utcMillis[i] = start + i * 3_600_000
    const hourOfDay = i % 24
    const dayOfYear = Math.floor(i / 24)
    const seasonal = 0.6 + 0.4 * Math.cos((2 * Math.PI * (dayOfYear - 172)) / 365)
    const daylight = Math.max(0, Math.sin((Math.PI * (hourOfDay - 6)) / 12))
    ghiWM2[i] = 950 * daylight * seasonal
    dniWM2[i] = 800 * daylight * seasonal
    dhiWM2[i] = 150 * daylight * seasonal
  }
  return {
    source: 'open-meteo',
    decomposition: 'passthrough',
    utcOffsetHours: -5,
    startUtcMillis: start as EpochMillis,
    utcMillis,
    irradianceOffsetMs: 0,
    ghiWM2,
    dniWM2,
    dhiWM2,
    dryBulbC: new Float32Array(HOURS).fill(12),
    dewPointC: new Float32Array(HOURS).fill(6),
    windSpeedMS: new Float32Array(HOURS).fill(2),
    pressureMb: new Float32Array(HOURS).fill(1013.25),
    provenance: {
      datasetLabel: 'synthetic-tmy',
      yearsCovered: [2021],
      license: 'CC0',
      attribution: 'test',
      retrievedUtcMillis: start as EpochMillis,
      isTypicalMeteorologicalYear: true,
    },
  }
}

const monthly = <T>(value: T): T[] => Array.from({ length: 12 }, () => value)

const site: Site = {
  id: siteId('site-1'),
  label: 'Amherst MA',
  location: { latitudeDeg: 42.37 as DegreesLatitude, longitudeDeg: -72.52 as DegreesLongitude },
  elevationM: 90 as Meters,
  timezone: 'America/New_York',
  timezoneBasis: 'upstream',
  utcOffsetHours: -5,
  koppenCode: 'Dfb',
  botanicalArea: null,
  hardiness: [],
  heatDaysAbove30C: 12,
  normals: {
    monthlyMeanTempC: monthly(12 as Celsius),
    monthlyMinTempC: monthly(4 as Celsius),
    monthlyMaxTempC: monthly(20 as Celsius),
    monthlyPrecipMm: monthly(90 as Millimeters),
    monthlyMeanDliMolM2Day: monthly(28),
    heatDaysAbove30C: 12,
    normalsPeriod: '1991-2020',
    source: 'open-meteo',
  },
  chill: {
    chillingHours: 1200 as never,
    utahChillUnits: 1000 as never,
    dynamicChillPortions: 60 as never,
    seasonStart: 305 as never,
    seasonEnd: 60 as never,
  },
  frost: [],
  seasonGdd: { base4C: 2600 as never, base10C: 1400 as never, percentile: 50 },
  soil: {
    phUnits: 6.4,
    textureClass: 'loam',
    drainage: 'well',
    effectiveDepthM: 0.7 as Meters,
    organicMatterFraction: 0.05 as Fraction,
    sourceId: 'user',
  },
  waterLimitation: {
    index: 0.2 as Fraction,
    band: banded(interval(0.15 as Fraction, 0.25 as Fraction), 0.8, 'confidence', 'soil-water', []),
    aridityIndex: 1.4,
    referenceEtMm: 700 as MillimetersPerYear,
    rainfallMm: 985 as MillimetersPerYear,
    method: 'fao56-penman-monteith',
    fallbackReason: null,
    limited: false,
  },
}

const pvArray: PvArray = {
  id: arrayId('array-1'),
  label: 'South rows',
  geometry: {
    collectorWidthM: 2 as Meters,
    pitchM: 6 as Meters,
    rowLengthM: 12 as Meters,
    rowCount: 3,
    modulesPerRow: 4,
    clearanceHeightM: 2.6 as Meters,
    rowAzimuthDeg: 180 as Degrees,
    originM: { xM: 0 as Meters, yM: 0 as Meters },
  },
  tracker: { mode: 'fixed', tiltDeg: 25 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
  module: {
    widthM: 1 as Meters,
    heightM: 2 as Meters,
    nameplateWp: 400 as WattsPeak,
    bifacialityFactor: 0.7 as Fraction,
    transmittanceFraction: 0 as Fraction,
    rearReflectance: 0.05 as Fraction,
    backsheet: 'glass-glass',
  },
  derived: {
    groundCoverRatio: 0.3333 as Fraction,
    projectedGroundCoverRatio: 0.3021 as Fraction,
    maxHeightM: 3.45 as Meters,
    nameplateDcKw: 4.8 as KilowattsDc,
    nameplateAcKw: 4 as KilowattsAc,
  },
}

const plot: GardenPlot = {
  id: plotId('plot-1'),
  groundCover: DEFAULT_GROUND_COVER,
  siteId: siteId('site-1'),
  label: 'Plot',
  boundary: {
    exterior: [
      { xM: -10 as Meters, yM: -10 as Meters },
      { xM: 10 as Meters, yM: -10 as Meters },
      { xM: 10 as Meters, yM: 10 as Meters },
      { xM: -10 as Meters, yM: 10 as Meters },
    ],
    holes: [],
  },
  northOffsetDeg: 0 as Degrees,
  originOffsetM: { xM: 0 as Meters, yM: 0 as Meters },
  obstructions: [],
  beds: [
    {
      id: bedId('bed-1'),
      label: 'Bed between rows',
      footprint: {
        exterior: [
          { xM: -3 as Meters, yM: 1 as Meters },
          { xM: 3 as Meters, yM: 1 as Meters },
          { xM: 3 as Meters, yM: 4 as Meters },
          { xM: -3 as Meters, yM: 4 as Meters },
        ],
        holes: [],
      },
      areaM2: 18 as SquareMeters,
      soil: site.soil,
      irrigation: {
        method: 'drip',
        available: true,
        appliedMmPerYear: 0 as never,
      },
      raisedHeightM: 0 as Meters,
      modifiers: [],
      waterHarvesting: [],
      plantings: [],
    },
  ],
  arrays: [pvArray],
}

describe('annual simulation pipeline', () => {
  it('bakes an annual DLI raster on the CPU reference backend', async () => {
    const series = weather()
    const started = Date.now()
    const result = await runSimulation(
      site,
      plot,
      series,
      {
        ...FINAL_OPTIONS,
        subdivision: 'tregenza-mf1',
        substepsPerHour: 1,
        windows: [],
        targetCellSizeM: 1.5 as Meters,
        backend: 'cpu-reference',
      },
      () => {},
    )
    const elapsed = Date.now() - started

    // there's one implementation, and this would notice a bake that ran without it
    expect(result.physics).toBe('rust')
    expect(result.raster.grid.cols).toBeGreaterThan(4)
    expect(result.raster.quality.sunDirectionCount).toBeGreaterThan(50)
    expect(result.bedLight).toHaveLength(1)
    const bed = result.bedLight[0]
    expect(bed?.cellCount).toBeGreaterThan(0)
    expect(bed?.annualMeanDliMolM2Day).toBeGreaterThan(0)

    const cells = result.raster.grid.cols * result.raster.grid.rows
    let shadedCells = 0
    for (let i = 0; i < cells; i += 1) {
      const under = at(result.raster.annualUnderArrayMolM2Day, i)
      const open = at(result.raster.annualOpenSkyMolM2Day, i)
      expect(open).toBeGreaterThan(0)
      // the panels' glass mirrors light down, which gives a few cells beside the rows 1.2% more than
      // the open sky does
      expect(under).toBeLessThanOrEqual(open * 1.02)
      expect(at(result.raster.skyViewFactor, i)).toBeGreaterThanOrEqual(0)
      expect(at(result.raster.skyViewFactor, i)).toBeLessThanOrEqual(1.001)
      if (under < open * 0.95) shadedCells += 1
    }
    // the array must actually cast a shadow somewhere in the plot
    expect(shadedCells).toBeGreaterThan(0)

    const june = monthlyRsrRaster(result.raster, 5)
    for (let i = 0; i < june.length; i += 1) {
      expect(at(june, i)).toBeGreaterThanOrEqual(0)
      expect(at(june, i)).toBeLessThanOrEqual(1)
    }

    const compliance = checkMassachusettsSmart({
      plot,
      raster: result.raster,
      growingWindow: { startMonth: 4, endMonth: 9 },
    })
    expect(compliance.isDetermination).toBe(false)
    expect(['meets-expedited-parameters', 'requires-exception-request']).toContain(
      compliance.overall,
    )

    // recorded for the performance budget in docs/ARCHITECTURE.md section 5
    expect(elapsed).toBeLessThan(120_000)
  }, 180_000)

  it('shades with a drawn house: same open sky, less light under the array beside it (Record 26)', async () => {
    const series = weather()
    const options = {
      ...FINAL_OPTIONS,
      subdivision: 'tregenza-mf1' as const,
      substepsPerHour: 1,
      windows: [],
      targetCellSizeM: 1.5 as Meters,
      backend: 'cpu-reference' as const,
    }
    const bare = await runSimulation(site, plot, series, options, () => {})

    // 6 m to the eaves, 10 x 8 m footprint, its near wall a meter south of the bed's near
    // edge at y = 1 m: this latitude's low sun comes from the south, so that is the side its
    // shadow reaches the bed from
    const house: Obstruction = {
      id: obstructionId('house-1'),
      kind: 'house',
      label: 'Test house',
      footprint: {
        exterior: [
          { xM: -5 as Meters, yM: -8 as Meters },
          { xM: 5 as Meters, yM: -8 as Meters },
          { xM: 5 as Meters, yM: 0 as Meters },
          { xM: -5 as Meters, yM: 0 as Meters },
        ],
        holes: [],
      },
      heightM: 6 as Meters,
    }
    const plotWithHouse: GardenPlot = { ...plot, obstructions: [house] }
    const shaded = await runSimulation(site, plotWithHouse, series, options, () => {})

    // the reference stays the open sky whether or not a house is drawn
    for (let m = 0; m < 12; m += 1) {
      const bareMonth = bare.raster.monthlyOpenSkyMolM2Day[m]
      const shadedMonth = shaded.raster.monthlyOpenSkyMolM2Day[m]
      if (bareMonth === undefined || shadedMonth === undefined) throw new Error('missing month')
      for (let i = 0; i < bareMonth.length; i += 1)
        expect(at(shadedMonth, i)).toBe(at(bareMonth, i))
    }

    // the bed sits a meter from the house's near wall, so its darkest cell should darken further
    const bedFootprint = plot.beds[0]?.footprint ?? { exterior: [], holes: [] }
    let bareMin = Infinity
    let shadedMin = Infinity
    for (const cell of cellsInside(bare.raster, bedFootprint)) {
      bareMin = Math.min(bareMin, at(bare.raster.annualUnderArrayMolM2Day, cell))
      shadedMin = Math.min(shadedMin, at(shaded.raster.annualUnderArrayMolM2Day, cell))
    }
    expect(shadedMin).toBeLessThan(bareMin)
  }, 30_000)

  it('shades a leaf-on month more than a leafless one, under a deciduous crown (Record 26)', async () => {
    // dryBulbC and dewPointC carry a real annual and diurnal cycle here, unlike the flat
    // `weather()` fixture above: the Growing Season Index (Decision Record 26) reads its leaf
    // calendar off temperature and humidity as well as day length, and a flat year would leave
    // day length alone to carry every assertion below
    const seasonalDryBulbC = Float32Array.from({ length: HOURS }, (_unused, i) => {
      const dayOfYear = Math.floor(i / 24)
      const hourOfDay = i % 24
      // the warmest day lags the solstice by about a month, as it does over land
      const annual = 8.5 + 13.5 * Math.cos((2 * Math.PI * (dayOfYear - 202)) / 365)
      const diurnal = 2.5 * Math.sin((2 * Math.PI * (hourOfDay - 6)) / 24)
      return annual + diurnal
    })
    const series: TmySeries = {
      ...weather(),
      dryBulbC: seasonalDryBulbC,
      dewPointC: Float32Array.from(seasonalDryBulbC, (t) => t - 3),
    }
    const options = {
      ...FINAL_OPTIONS,
      subdivision: 'tregenza-mf1' as const,
      substepsPerHour: 1,
      windows: [],
      targetCellSizeM: 1.5 as Meters,
      backend: 'cpu-reference' as const,
    }

    // self-check: July inside the leaf-on window, January outside it, or the assertions below
    // would compare two leaf-on (or two leafless) months and prove nothing
    const inLeaf = leafOnMonthsFor(site, series)
    expect(inLeaf[6]).toBe(true)
    expect(inLeaf[0]).toBe(false)

    const tree: Tree = {
      id: obstructionId('tree-1'),
      kind: 'tree',
      label: 'Test tree',
      footprint: {
        exterior: [
          { xM: -2.5 as Meters, yM: -6 as Meters },
          { xM: 2.5 as Meters, yM: -6 as Meters },
          { xM: 2.5 as Meters, yM: -1 as Meters },
          { xM: -2.5 as Meters, yM: -1 as Meters },
        ],
        holes: [],
      },
      crownBaseM: 2 as Meters,
      heightM: 7 as Meters,
      evergreen: false,
      transmittance: 0.15 as Fraction,
      leaflessTransmittance: 0.55 as Fraction,
    }
    const plotWithTree: GardenPlot = { ...plot, obstructions: [tree] }
    const result = await runSimulation(site, plotWithTree, series, options, () => {})

    const crownIndices = cellsInside(result.raster, tree.footprint)
    expect(crownIndices.length).toBeGreaterThan(0)

    const underOverOpenRatio = (month: number): number => {
      const under = monthValue(result.raster.monthlyUnderArrayMolM2Day, month)
      const open = monthValue(result.raster.monthlyOpenSkyMolM2Day, month)
      let underSum = 0
      let openSum = 0
      for (const cell of crownIndices) {
        underSum += at(under, cell)
        openSum += at(open, cell)
      }
      return openSum > 0 ? underSum / openSum : 0
    }

    // July (leaf-on, transmittance 0.15) lets less light through than January (leafless, 0.55)
    expect(underOverOpenRatio(6)).toBeLessThan(underOverOpenRatio(0))
  }, 30_000)

  it('disposes of the backend when a bake is stopped partway', async () => {
    disposed = 0
    const stopped = runSimulation(
      site,
      plot,
      weather(),
      {
        ...FINAL_OPTIONS,
        subdivision: 'tregenza-mf1',
        substepsPerHour: 1,
        targetCellSizeM: 3 as Meters,
        backend: 'cpu-reference',
      },
      () => {
        throw new Error('stopped')
      },
    )
    await expect(stopped).rejects.toThrow('stopped')
    expect(disposed).toBe(1)
  }, 30_000)

  it('bakes 8760 h x 4 sub-steps of solar position inside the 8 ms class budget', () => {
    const series = weather()
    const substepped = new Float64Array(HOURS * 4)
    for (let h = 0; h < HOURS; h += 1) {
      for (let k = 0; k < 4; k += 1) substepped[h * 4 + k] = at(series.utcMillis, h) + k * 900_000
    }
    const observer = observerFor(site)
    const started = performance.now()
    const position = solarPositionSeries(substepped, observer, 'nrel-spa')
    const elapsed = performance.now() - started
    expect(position.count).toBe(HOURS * 4)
    expect(elapsed).toBeLessThan(5000)
  })

  it('reads the sun, the closure and the sky at the moment each row stands for', async () => {
    const series: TmySeries = {
      ...weather(),
      irradianceOffsetMs: 1_800_000,
      provenance: { ...weather().provenance, datasetLabel: 'synthetic-tmy, half an hour in' },
    }
    const options = {
      ...FINAL_OPTIONS,
      subdivision: 'tregenza-mf1' as const,
      substepsPerHour: 2,
      windows: [],
      targetCellSizeM: 3 as Meters,
      backend: 'cpu-reference' as const,
    }
    const calls = await recordCoreCalls(() => runSimulation(site, plot, series, options, () => {}))

    // one sun an hour at the moment the row stands for, and the beam's sub-steps around it
    expect(calls.sunAt.some((asked) => sameInstants(asked, irradianceInstants(series)))).toBe(true)
    expect(calls.sunAt.some((asked) => sameInstants(asked, irradianceInstants(series, 2)))).toBe(
      true,
    )
    // and none at the starts of the hours
    expect(calls.sunAt.some((asked) => sameInstants(asked, series.utcMillis))).toBe(false)
    // the closure reads that same hourly sun
    expect(calls.decomposedAt.some((read) => sameInstants(read, irradianceInstants(series)))).toBe(
      true,
    )
  }, 30_000)

  it('poses the panels at the moment the peak hour stands for', async () => {
    const series: TmySeries = {
      ...weather(),
      irradianceOffsetMs: 1_800_000,
      provenance: {
        ...weather().provenance,
        datasetLabel: 'synthetic-tmy, half an hour in, posed',
      },
    }
    const options = {
      ...FINAL_OPTIONS,
      subdivision: 'tregenza-mf1' as const,
      substepsPerHour: 1,
      windows: [],
      targetCellSizeM: 3 as Meters,
      backend: 'cpu-reference' as const,
    }
    posedAt.length = 0
    await runSimulation(site, plot, series, options, () => {})
    // the extent of the scene poses the panels at instant 0, and the peak hour's pose is the one
    // that follows: half an hour into an hour, where this series' rows stand, and one of the
    // instants the sun was read at
    const [peak = Number.NaN] = posedAt.filter((instant) => instant !== 0)
    expect(peak % 3_600_000).toBe(1_800_000)
    expect(Array.from(irradianceInstants(series))).toContain(peak)
  }, 30_000)

  it("keys the memo on anything that moves a shadow and nothing that doesn't", () => {
    const series = weather()
    const options = { ...FINAL_OPTIONS, backend: 'cpu-reference' as const }
    const base = simCacheKey(site, plot, series, options)
    expect(simCacheKey(site, plot, series, options)).toBe(base)
    expect(simCacheKey(site, { ...plot, label: 'renamed' }, series, options)).toBe(base)
    // the ground the light covers reaches to the outline, so a wider plot isn't lit from memory
    const outline = plot.boundary.exterior.map(({ xM, yM }) => ({
      xM: (xM * 2) as Meters,
      yM: (yM * 2) as Meters,
    }))
    expect(
      simCacheKey(site, { ...plot, boundary: { exterior: outline, holes: [] } }, series, options),
    ).not.toBe(base)

    const tilted: GardenPlot = {
      ...plot,
      arrays: [
        {
          ...pvArray,
          tracker: { mode: 'fixed', tiltDeg: 30 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
        },
      ],
    }
    expect(simCacheKey(site, tilted, series, options)).not.toBe(base)

    const widened: GardenPlot = {
      ...plot,
      arrays: [{ ...pvArray, geometry: { ...pvArray.geometry, pitchM: 8 as Meters } }],
    }
    expect(simCacheKey(site, widened, series, options)).not.toBe(base)
    expect(
      simCacheKey(site, plot, series, { ...options, targetCellSizeM: 0.25 as Meters }),
    ).not.toBe(base)

    // a house drawn after a bake at this arrangement must miss the memo, and so must the same
    // house moved or raised: without the house in the key, a houseless field reads back as the
    // house's own
    const house: Obstruction = {
      id: obstructionId('house-1'),
      kind: 'house',
      label: 'House 1',
      footprint: {
        exterior: [
          { xM: -5 as Meters, yM: -8 as Meters },
          { xM: 5 as Meters, yM: -8 as Meters },
          { xM: 5 as Meters, yM: 0 as Meters },
          { xM: -5 as Meters, yM: 0 as Meters },
        ],
        holes: [],
      },
      heightM: 6 as Meters,
    }
    const housed = simCacheKey(site, { ...plot, obstructions: [house] }, series, options)
    expect(housed).not.toBe(base)
    const moved = {
      ...house,
      footprint: {
        ...house.footprint,
        exterior: house.footprint.exterior.map((p) => ({ ...p, yM: (p.yM - 1) as Meters })),
      },
    }
    expect(simCacheKey(site, { ...plot, obstructions: [moved] }, series, options)).not.toBe(housed)
    expect(
      simCacheKey(
        site,
        { ...plot, obstructions: [{ ...house, heightM: 8 as Meters }] },
        series,
        options,
      ),
    ).not.toBe(housed)

    // a tree changes what the bake shades with the same way: adding one, changing what it lets
    // through, or flipping whether it drops its leaves must each miss the memo too
    const tree: Tree = {
      id: obstructionId('tree-1'),
      kind: 'tree',
      label: 'Tree 1',
      footprint: {
        exterior: [
          { xM: -2.5 as Meters, yM: -6 as Meters },
          { xM: 2.5 as Meters, yM: -6 as Meters },
          { xM: 2.5 as Meters, yM: -1 as Meters },
          { xM: -2.5 as Meters, yM: -1 as Meters },
        ],
        holes: [],
      },
      crownBaseM: 2 as Meters,
      heightM: 7 as Meters,
      evergreen: false,
      transmittance: 0.15 as Fraction,
      leaflessTransmittance: 0.55 as Fraction,
    }
    const treed = simCacheKey(site, { ...plot, obstructions: [tree] }, series, options)
    expect(treed).not.toBe(base)
    expect(
      simCacheKey(
        site,
        { ...plot, obstructions: [{ ...tree, transmittance: 0.3 as Fraction }] },
        series,
        options,
      ),
    ).not.toBe(treed)
    expect(
      simCacheKey(site, { ...plot, obstructions: [{ ...tree, evergreen: true }] }, series, options),
    ).not.toBe(treed)
  })
})

describe('the memo key of a tracker whose module plane stands above its axis', () => {
  const series = weather()
  const options = { ...FINAL_OPTIONS, backend: 'cpu-reference' as const }
  const following: PvArray['tracker'] = {
    mode: 'single-axis-horizontal-ns',
    axisTiltDeg: 0 as Degrees,
    axisAzimuthDeg: 180 as Degrees,
    maxRotationDeg: 60 as Degrees,
    backtracking: true,
  }
  const keyOf = (tracker: PvArray['tracker'], moduleHeightM = 2): string =>
    simCacheKey(
      site,
      {
        ...plot,
        arrays: [
          { ...pvArray, tracker, module: { ...pvArray.module, heightM: moduleHeightM as Meters } },
        ],
      },
      series,
      options,
    )

  it("keys the memo on the height the bake poses the plane at, stored or by the module's stack", () => {
    // the 2 m collector over 2 m modules is one high, so the default is 0.1 m
    const byStack = keyOf(following)
    expect(keyOf(following)).toBe(byStack)
    expect(keyOf({ ...following, panelsAboveAxisM: 0.35 as Meters })).not.toBe(byStack)
    expect(keyOf({ ...following, panelsAboveAxisM: 0 as Meters })).not.toBe(byStack)
    // the same tracker over modules that stack two high is posed at the stacked default, which the
    // tracker's own fields don't say
    expect(keyOf(following, 1)).not.toBe(byStack)
    // and modules that stack the same height read the same, whatever their own height
    expect(keyOf(following, 1.4)).toBe(byStack)
    // a stored height equal to the default keys apart from the default, which costs a re-bake and
    // no wrong figure
    expect(keyOf({ ...following, panelsAboveAxisM: 0.1 as Meters })).not.toBe(byStack)
    expect(keyOf({ ...following, panelsAboveAxisM: 0.1 as Meters }, 1.4)).toBe(
      keyOf({ ...following, panelsAboveAxisM: 0.1 as Meters }),
    )
  })

  it('leaves a fixed row alone, whatever its module stacks', () => {
    const fixed: PvArray['tracker'] = {
      mode: 'fixed',
      tiltDeg: 30 as Degrees,
      surfaceAzimuthDeg: 180 as Degrees,
    }
    expect(keyOf(fixed, 1)).toBe(keyOf(fixed))
  })
})

describe('the sky of a tracking array, cast in a pose for each group of hours', () => {
  const series = weather()
  const baked = (
    arrays: readonly PvArray[],
    poses: number,
    beds = plot.beds,
    year: TmySeries = series,
    maxSkyPoseCount = FINAL_OPTIONS.maxSkyPoseCount,
  ) =>
    runSimulation(
      site,
      { ...plot, beds, arrays },
      year,
      {
        ...FINAL_OPTIONS,
        subdivision: 'tregenza-mf1',
        substepsPerHour: 1,
        windows: [],
        targetCellSizeM: 1.5 as Meters,
        backend: 'cpu-reference',
        trackerSkyPoses: poses,
        maxSkyPoseCount,
      },
      () => {},
    )

  // north-south rows 2 m wide and 6 m apart on an axis 2.6 m up, which turn about it
  const turning = (tracker: PvArray['tracker']): PvArray => ({
    ...pvArray,
    geometry: { ...pvArray.geometry, rowAzimuthDeg: 0 as Degrees, clearanceHeightM: 2.6 as Meters },
    tracker,
  })
  // the module plane stands on the axis in both, which is what makes a tracker at a pose the same
  // quads as a fixed row at that tilt, as these tests hold it to be. A plane above the axis is a
  // tracker's alone, and has its own tests
  const FOLLOWING: PvArray['tracker'] = {
    mode: 'single-axis-horizontal-ns',
    axisTiltDeg: 0 as Degrees,
    axisAzimuthDeg: 180 as Degrees,
    maxRotationDeg: 60 as Degrees,
    backtracking: true,
    panelsAboveAxisM: 0 as Meters,
  }
  const ALL_DAY: PvArray['tracker'] = {
    mode: 'single-axis-crop-favoring',
    axisTiltDeg: 0 as Degrees,
    axisAzimuthDeg: 180 as Degrees,
    maxRotationDeg: 60 as Degrees,
    backtracking: true,
    trackFromSolarHour: 12,
    trackUntilSolarHour: 12,
    panelsAboveAxisM: 0 as Meters,
  }

  // the synthetic hours moved five hours later, so the sun's day is as long before solar noon as after
  const shifted = (values: Float32Array) =>
    Float32Array.from(values, (_value, hour) => at(values, (hour + HOURS - 5) % HOURS))
  const centered: TmySeries = {
    ...series,
    // the bake keeps the last site's sky under the series' label, so a changed year needs its own
    provenance: { ...series.provenance, datasetLabel: 'synthetic-tmy-centered' },
    ghiWM2: shifted(series.ghiWM2),
    dniWM2: shifted(series.dniWM2),
    dhiWM2: shifted(series.dhiWM2),
  }

  const sameBytes = (a: Float32Array, b: Float32Array): boolean =>
    Buffer.from(a.buffer, a.byteOffset, a.byteLength).equals(
      Buffer.from(b.buffer, b.byteOffset, b.byteLength),
    )

  it("changes nothing for fixed rows, whatever the number of poses: one pose, the raster's own", async () => {
    const one = await baked([pvArray], 1)
    const nine = await baked([pvArray], 9)
    expect(one.raster.quality.skyPoseCount).toBe(1)
    expect(nine.raster.quality.skyPoseCount).toBe(1)
    expect(
      sameBytes(one.raster.annualUnderArrayMolM2Day, nine.raster.annualUnderArrayMolM2Day),
    ).toBe(true)
    expect(sameBytes(one.raster.skyViewFactor, nine.raster.skyViewFactor)).toBe(true)
    for (let m = 0; m < 12; m += 1) {
      expect(
        sameBytes(
          monthValue(one.raster.monthlyUnderArrayMolM2Day, m),
          monthValue(nine.raster.monthlyUnderArrayMolM2Day, m),
        ),
      ).toBe(true)
    }
  }, 60_000)

  it('casts each row as one quad, which shades what a quad a module does', async () => {
    for (const array of [pvArray, turning(FOLLOWING)]) {
      const { modulesPerRow, rowCount } = array.geometry
      expect(modulesPerRow).toBeGreaterThan(1)
      panelCounts.length = 0
      const rows = (await baked([array], 3)).raster
      // the first call poses the scene's extent, which keeps the plot's own modules
      expect(new Set(panelCounts.slice(1))).toEqual(new Set([rowCount]))

      panelCounts.length = 0
      castInstead = [array]
      const modules = (
        await baked([array], 3).finally(() => {
          castInstead = null
        })
      ).raster
      expect(new Set(panelCounts)).toEqual(new Set([rowCount * modulesPerRow]))

      for (let month = 0; month < 12; month += 1) {
        const open = monthValue(rows.monthlyOpenSkyMolM2Day, month)
        const a = monthValue(rows.monthlyUnderArrayMolM2Day, month)
        const b = monthValue(modules.monthlyUnderArrayMolM2Day, month)
        expect(a.length).toBe(b.length)
        for (let cell = 0; cell < a.length; cell += 1) {
          expect(Math.abs(at(a, cell) - at(b, cell))).toBeLessThanOrEqual(1e-6 * at(open, cell))
        }
      }
      for (let cell = 0; cell < rows.skyViewFactor.length; cell += 1) {
        expect(at(rows.skyViewFactor, cell)).toBeCloseTo(at(modules.skyViewFactor, cell), 6)
      }
    }
  }, 120_000)

  it('casts a dual axis a quad a module, under 577 patches where 2,305 are asked for', async () => {
    const dual = turning({
      mode: 'dual-axis',
      maxRotationDeg: 60 as Degrees,
      minElevationDeg: 10 as Degrees,
    })
    panelCounts.length = 0
    const { raster } = await runSimulation(
      site,
      { ...plot, arrays: [dual] },
      series,
      {
        ...FINAL_OPTIONS,
        substepsPerHour: 1,
        windows: [],
        targetCellSizeM: 1.5 as Meters,
        backend: 'cpu-reference',
      },
      () => {},
    )
    expect(raster.quality.subdivision).toBe('reinhart-mf2')
    const { rowCount, modulesPerRow } = dual.geometry
    expect(new Set(panelCounts)).toEqual(new Set([rowCount * modulesPerRow]))
  }, 120_000)

  it('casts the sky in a pose for each interval of rotation, and one at rest on its own', async () => {
    // every synthetic hour with sky falls before solar noon, so no interval stands level and the
    // pose at rest, which carries the sky view factor, is a group of its own
    expect((await baked([turning(FOLLOWING)], 1)).raster.quality.skyPoseCount).toBe(2)
    expect((await baked([turning(FOLLOWING)], 2)).raster.quality.skyPoseCount).toBe(3)
    expect((await baked([turning(FOLLOWING)], 3)).raster.quality.skyPoseCount).toBe(4)
  }, 120_000)

  it('casts the sky in no more poses than the bake is allowed', async () => {
    // three intervals cast four poses, as above, so a cap of three leaves two intervals and the
    // pose at rest
    const capped = await baked([turning(FOLLOWING)], 3, plot.beds, series, 3)
    expect(capped.raster.quality.skyPoseCount).toBe(3)
  }, 60_000)

  it('lands within a fraction of a percent of the light many more poses give, on a year centered on solar noon', async () => {
    for (const tracker of [FOLLOWING, ALL_DAY]) {
      const arrays = [turning(tracker)]
      const many = (await baked(arrays, 36, plot.beds, centered)).raster.annualUnderArrayMolM2Day
      // a cell reading under 1 mol/m2/day is left out, since a percent of it is a few hundredths
      const lit = Array.from(many.keys()).filter((cell) => at(many, cell) >= 1)
      const against = async (poses: number) => {
        const got = (await baked(arrays, poses, plot.beds, centered)).raster
          .annualUnderArrayMolM2Day
        const differences = lit.map(
          (cell) => Math.abs(at(got, cell) - at(many, cell)) / at(many, cell),
        )
        return {
          worst: Math.max(...differences),
          mean: differences.reduce((sum, difference) => sum + difference, 0) / lit.length,
        }
      }
      const one = await against(1)
      const nine = await against(9)
      // measured on this year at 0.8% and 0.14%, and 5% to 7% at one pose
      expect(nine.worst).toBeLessThan(0.015)
      expect(nine.mean).toBeLessThan(0.003)
      expect(one.worst).toBeGreaterThan(3 * nine.worst)
    }
  }, 120_000)

  it("is the sum of the skies of fixed rows posed as each group's, each given only its own hours", async () => {
    // no light passes between the ground and the panels' backs, so the sky view factor, which a
    // tracking plot reads at rest and a fixed row at its pose, doesn't enter
    const tracker: PvArray = {
      ...turning(FOLLOWING),
      module: { ...pvArray.module, rearReflectance: 0 as Fraction },
    }
    const poses = 3
    const instants = irradianceInstants(centered)
    const position = solarPositionSeries(instants, observerFor(site), 'nrel-spa')
    const closed = resolveWeather(centered, position)
    const groups = groupSkyHours(
      [tracker],
      skyHoursOf(closed, position),
      position,
      closed.dhiWM2,
      site.location.latitudeDeg,
      poses,
    )
    expect(groups.filter((group) => group.hours.length > 0).length).toBeGreaterThan(1)

    // one bed over every pose of the panels, so every bake has the same grid whichever pose it casts in
    const [first] = plot.beds
    if (first === undefined) throw new Error('the plot has no bed')
    const everywhere = [
      {
        ...first,
        footprint: {
          exterior: [
            { xM: -14 as Meters, yM: -10 as Meters },
            { xM: 14 as Meters, yM: -10 as Meters },
            { xM: 14 as Meters, yM: 10 as Meters },
            { xM: -14 as Meters, yM: 10 as Meters },
          ],
          holes: [],
        },
      },
    ]
    const labeled = (year: TmySeries, label: string): TmySeries => ({
      ...year,
      provenance: { ...year.provenance, datasetLabel: label },
    })
    // the year's beam alone, from the year as the bake closes it, so what a bake's light has taken
    // away leaves its diffuse
    const withoutSky = (year: TmySeries, label: string): TmySeries => {
      const sun = solarPositionSeries(irradianceInstants(year), observerFor(site), 'nrel-spa')
      const { dniWM2 } = resolveWeather(year, sun)
      return {
        ...labeled(year, label),
        dniWM2,
        ghiWM2: Float32Array.from(dniWM2, (dni, hour) =>
          Math.max(0, dni * Math.cos(((90 - at(sun.apparentElevationDeg, hour)) * Math.PI) / 180)),
        ),
        dhiWM2: new Float32Array(HOURS),
      }
    }
    const diffuseOf = async (array: PvArray, year: TmySeries, label: string) => {
      const total = (await baked([array], poses, everywhere, labeled(year, label))).raster
      const beam = (await baked([array], poses, everywhere, withoutSky(year, `${label} beam`)))
        .raster
      return Float32Array.from(
        total.annualUnderArrayMolM2Day,
        (value, cell) => value - at(beam.annualUnderArrayMolM2Day, cell),
      )
    }

    const whole = await diffuseOf(tracker, centered, 'whole')
    const sum = new Float64Array(whole.length)
    for (const [index, group] of groups.entries()) {
      if (group.poseHour === null) continue
      const hour = group.poseHour
      const posed = actualGeometry.panelSnapshot(
        [tracker],
        at(instants, hour) as EpochMillis,
        at(position.geometricElevationDeg, hour) as Degrees,
        at(position.azimuthDeg, hour) as Degrees,
        site.location.latitudeDeg,
      ).panels
      const [panel] = posed
      if (panel === undefined) throw new Error('the tracking array has no panels')
      // a fixed row standing as the tracker does at that hour
      const stands: PvArray = {
        ...tracker,
        geometry: {
          ...tracker.geometry,
          clearanceHeightM: Math.min(
            ...panel.corners.vertices.map((vertex) => vertex.zM),
          ) as Meters,
        },
        tracker: {
          mode: 'fixed',
          tiltDeg: panel.tiltDeg,
          surfaceAzimuthDeg: panel.surfaceAzimuthDeg,
        },
      }
      const twin = actualGeometry.panelSnapshot(
        [stands],
        at(instants, hour) as EpochMillis,
        30 as Degrees,
        180 as Degrees,
        site.location.latitudeDeg,
      ).panels
      for (const [row, quad] of posed.entries()) {
        for (const [corner, vertex] of quad.corners.vertices.entries()) {
          const other = twin[row]?.corners.vertices[corner]
          expect(Math.abs((other?.xM ?? Number.NaN) - vertex.xM)).toBeLessThan(1e-9)
          expect(Math.abs((other?.yM ?? Number.NaN) - vertex.yM)).toBeLessThan(1e-9)
          expect(Math.abs((other?.zM ?? Number.NaN) - vertex.zM)).toBeLessThan(1e-9)
        }
      }
      // the year with only this group's hours in it, each of them whole
      const keep = new Set(group.hours)
      const only = (values: Float32Array) =>
        Float32Array.from(values, (value, at_) => (keep.has(at_) ? value : 0))
      const part = await diffuseOf(
        stands,
        {
          ...centered,
          ghiWM2: only(centered.ghiWM2),
          dniWM2: only(centered.dniWM2),
          dhiWM2: only(centered.dhiWM2),
        },
        `group ${index}`,
      )
      for (let cell = 0; cell < sum.length; cell += 1) sum[cell] = (sum[cell] ?? 0) + at(part, cell)
    }

    let worst = 0
    let lit = 0
    for (let cell = 0; cell < whole.length; cell += 1) {
      if (at(whole, cell) < 1) continue
      lit += 1
      worst = Math.max(worst, Math.abs((sum[cell] ?? 0) - at(whole, cell)) / at(whole, cell))
    }
    expect(lit).toBeGreaterThan(100)
    // measured at 4e-7, the single-precision rasters' own rounding
    expect(worst).toBeLessThan(1e-5)
  }, 120_000)

  it("reads a tracking plot's sky view factor off the panels at rest, as a flat fixed row's", async () => {
    // the pose the tracker takes at night is the one a fixed row at no tilt, facing across the axis, has
    const flat: PvArray = {
      ...turning(FOLLOWING),
      tracker: { mode: 'fixed', tiltDeg: 0 as Degrees, surfaceAzimuthDeg: 270 as Degrees },
    }
    const night = actualGeometry.panelSnapshot(
      [turning(FOLLOWING)],
      0 as EpochMillis,
      -90 as Degrees,
      0 as Degrees,
      site.location.latitudeDeg,
    ).panels
    const level = actualGeometry.panelSnapshot(
      [flat],
      0 as EpochMillis,
      30 as Degrees,
      180 as Degrees,
      site.location.latitudeDeg,
    ).panels
    expect(night.map((panel) => panel.corners)).toEqual(level.map((panel) => panel.corners))

    // two poses stand either side of level, so the factor is built in a group of its own at the
    // night pose, exactly
    const [turned, fixed] = await Promise.all([baked([turning(FOLLOWING)], 2), baked([flat], 2)])
    expect(turned.raster.quality.skyPoseCount).toBe(3)
    const a = turned.raster.skyViewFactor
    const b = fixed.raster.skyViewFactor
    expect(a.length).toBe(b.length)
    let worst = 0
    for (let i = 0; i < a.length; i += 1) worst = Math.max(worst, Math.abs(at(a, i) - at(b, i)))
    expect(worst).toBeLessThan(1e-6)
  }, 120_000)

  // rows that run east and west beside the north-south ones, on an axis at right angles to theirs
  const across: PvArray = {
    ...turning({ ...FOLLOWING, axisAzimuthDeg: 90 as Degrees }),
    id: arrayId('array-2'),
    geometry: {
      ...turning(FOLLOWING).geometry,
      rowAzimuthDeg: 90 as Degrees,
      originM: { xM: 16 as Meters, yM: 0 as Meters },
    },
  }

  it('lifts the limits for speed in the precise check, and keeps the squares and steps where poses multiply', () => {
    const lifted = {
      ...FINAL_OPTIONS,
      dualAxisSubdivision: FINAL_OPTIONS.subdivision,
      substepsPerHour: 12,
      sunBinningDeg: 1 as Degrees,
      maxSkyPoseCount: Number.POSITIVE_INFINITY,
    }
    const finer = { ...lifted, targetCellSizeM: 0.06 as Meters, trackerSkyPoses: 36 }
    expect(preciseOptionsFor([])).toEqual(finer)
    expect(preciseOptionsFor([pvArray, turning(FOLLOWING)])).toEqual(finer)
    expect(preciseOptionsFor([turning(FOLLOWING), across])).toEqual(lifted)
    const dual: PvArray['tracker'] = {
      mode: 'dual-axis',
      maxRotationDeg: 60 as Degrees,
      minElevationDeg: 10 as Degrees,
    }
    expect(preciseOptionsFor([turning(dual)])).toEqual(lifted)
  })

  // a test has no WebGL2, which is where a light check falls back on the CPU
  it('stops a precise check that would fall back on the CPU, and lets a light check', async () => {
    const coarse = {
      subdivision: 'tregenza-mf1' as const,
      windows: [],
      targetCellSizeM: 3 as Meters,
      backend: 'webgl2-shadowmap' as const,
    }
    const bake = (options: ReturnType<typeof preciseOptionsFor>) =>
      runSimulation(site, plot, weather(), { ...options, ...coarse }, () => {})
    expect((await bake({ ...FINAL_OPTIONS, substepsPerHour: 1 })).raster.grid.cols).toBeGreaterThan(
      0,
    )
    await expect(bake(preciseOptionsFor(plot.arrays))).rejects.toThrow('graphics processor')
  }, 60_000)

  it('casts two trackers in more poses than the light check allows, each built as it is read', async () => {
    posedAt.length = 0
    const both = [turning(FOLLOWING), across]
    const { raster } = await baked(both, 18, plot.beds, centered, Number.POSITIVE_INFINITY)
    const poses = raster.quality.skyPoseCount ?? 0
    expect(poses).toBeGreaterThan(FINAL_OPTIONS.maxSkyPoseCount)
    if (handed === null) throw new Error('the CPU reference was never asked')
    const { request, posedBefore } = handed
    // the groups' panels are posed as the bake reads them, so few poses come before it
    expect(posedBefore).toBeLessThan(poses)
    // and the groups can be read again, to the same panels and weights
    const first = [...request.poseGroups]
    expect(first).toHaveLength(poses)
    expect([...request.poseGroups]).toEqual(first)
    // each read builds the weights anew, so no walk leaves them held
    expect([...request.poseGroups][0]?.weights).not.toBe(first[0]?.weights)
    // a beam bin's panels aren't kept either
    expect(request.beamPanels?.(0)).not.toBe(request.beamPanels?.(0))
  }, 120_000)
})
