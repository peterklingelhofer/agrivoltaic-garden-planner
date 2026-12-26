import { describe, expect, it } from 'bun:test'
import type { GridSpec, Polygon2D } from '../types/geo'
import type { Bed, GardenPlot } from '../types/garden'
import { arrayId, bedId, plotId, siteId } from '../types/ids'
import { DEFAULT_GROUND_COVER } from '../types/ground'
import type { DliRaster, LightPlane, RasterQuality } from '../types/light'
import type { PvArray } from '../types/pv'
import type {
  ByMonth,
  Degrees,
  Fraction,
  Meters,
  MolPerM2Day,
  SquareMeters,
  WattsPeak,
} from '../types/units'
import type { KilowattsAc, KilowattsDc } from '../types/units'
import { bedLight, cellSharesInPolygon, homogeneity, seasonLight } from './aggregate'
import { checkAllRegimes, checkMassachusettsSmart, MA_GROWING_SEASON_HOURS } from './compliance'
import { at } from './math'
import {
  applyInterreflection,
  dliRasterFromAccumulation,
  lightPlaneFromAccumulation,
  monthlyRsrRaster,
  rasterTransferables,
} from './raster'
import { pointInPolygon } from './shading'
import { byMonth, molPerM2FromWhPerM2 } from './units'
import type { AccumulationResult } from './backend'

const COLS = 8
const ROWS = 8
const CELLS = COLS * ROWS

const grid: GridSpec = {
  extent: { minXM: 0 as Meters, minYM: 0 as Meters, maxXM: 8 as Meters, maxYM: 8 as Meters },
  cellSizeM: 1 as Meters,
  cols: COLS,
  rows: ROWS,
}

const quality: RasterQuality = {
  subdivision: 'reinhart-mf2',
  sunDirectionCount: 700,
  substepsPerHour: 4,
  parFraction: 0.45 as Fraction,
  photonConversionUmolPerJ: 4.57,
  interreflectionApplied: false,
  seasonalParHalfWidthFraction: 0.1 as Fraction,
}

const accumulation = (beam: number, diffuse: number, svf: number): AccumulationResult => ({
  beamWhPerM2: new Float32Array(CELLS).fill(beam),
  diffuseWhPerM2: new Float32Array(CELLS).fill(diffuse),
  windowWhPerM2: [],
  monthlyBeamWhPerM2: Array.from({ length: 12 }, () => new Float32Array(CELLS).fill(beam / 12)),
  monthlyDiffuseWhPerM2: Array.from({ length: 12 }, () =>
    new Float32Array(CELLS).fill(diffuse / 12),
  ),
  skyViewFactor: new Float32Array(CELLS).fill(svf),
  above: [],
  backend: 'cpu-reference',
  elapsedMs: 1,
})

// 1000 kWh/m2/yr of beam plus 400 of diffuse is a plausible temperate open-sky total
const openSky = accumulation(1_000_000, 400_000, 1)
const underArray = accumulation(400_000, 260_000, 0.6)

const raster = (): DliRaster => dliRasterFromAccumulation(grid, underArray, openSky, quality)

// 66% transmission everywhere clears the MA SMART per-point 50% floor
const compliantRaster = (): DliRaster =>
  dliRasterFromAccumulation(grid, accumulation(600_000, 320_000, 0.75), openSky, quality)

const square = (minX: number, minY: number, size: number): Polygon2D => ({
  exterior: [
    { xM: minX as Meters, yM: minY as Meters },
    { xM: (minX + size) as Meters, yM: minY as Meters },
    { xM: (minX + size) as Meters, yM: (minY + size) as Meters },
    { xM: minX as Meters, yM: (minY + size) as Meters },
  ],
  holes: [],
})

const bedOn = (footprint: Polygon2D): Pick<Bed, 'id' | 'footprint' | 'raisedHeightM'> => ({
  id: bedId('bed-1'),
  footprint,
  raisedHeightM: 0.35 as Meters,
})

describe('DLI raster assembly', () => {
  it('converts accumulated Wh/m2 into a daily light integral', () => {
    const built = raster()
    const expected = molPerM2FromWhPerM2(1_000_000 + 400_000, 0.45) / 365
    expect(at(built.annualOpenSkyMolM2Day, 0)).toBeCloseTo(expected, 4)
    // a mid-latitude open-sky annual mean DLI lands in the high twenties
    expect(at(built.annualOpenSkyMolM2Day, 0)).toBeGreaterThan(20)
    expect(at(built.annualOpenSkyMolM2Day, 0)).toBeLessThan(40)
  })

  it('never lets an under-array cell exceed the open sky', () => {
    const built = raster()
    for (let i = 0; i < CELLS; i += 1) {
      expect(at(built.annualUnderArrayMolM2Day, i)).toBeLessThanOrEqual(
        at(built.annualOpenSkyMolM2Day, i) + 1e-6,
      )
    }
  })

  it('derives a monthly RSR raster inside [0,1]', () => {
    const rsr = monthlyRsrRaster(raster(), 5)
    for (let i = 0; i < rsr.length; i += 1) {
      expect(at(rsr, i)).toBeGreaterThanOrEqual(0)
      expect(at(rsr, i)).toBeLessThanOrEqual(1)
    }
    expect(at(rsr, 0)).toBeCloseTo(1 - 660_000 / 1_400_000, 5)
  })

  it('applies the inter-reflection term E / (1 - rho_g (1 - SVF) rho_m) once only', () => {
    const base = raster()
    const white = applyInterreflection(base, 0.25 as Fraction, 0.7 as Fraction)
    const gain = 1 / (1 - 0.25 * (1 - 0.6) * 0.7)
    expect(
      at(white.annualUnderArrayMolM2Day, 0) / at(base.annualUnderArrayMolM2Day, 0),
    ).toBeCloseTo(gain, 6)
    // 3-8% for a white backsheet over grass
    expect(gain).toBeGreaterThan(1.03)
    expect(gain).toBeLessThan(1.08)
    expect(white.quality.interreflectionApplied).toBe(true)
    expect(applyInterreflection(white, 0.25 as Fraction, 0.7 as Fraction)).toBe(white)
    // glass-glass rear over grass is under 1% and safely ignorable
    const glass = applyInterreflection(base, 0.2 as Fraction, 0.05 as Fraction)
    expect(
      at(glass.annualUnderArrayMolM2Day, 0) / at(base.annualUnderArrayMolM2Day, 0),
    ).toBeLessThan(1.01)
  })

  it('lists every Float32Array buffer as a transferable', () => {
    const buffers = rasterTransferables(raster())
    expect(buffers).toHaveLength(3 + 24)
    expect(new Set(buffers).size).toBe(buffers.length)

    const plane = (heightM: number): LightPlane =>
      lightPlaneFromAccumulation(
        heightM as Meters,
        grid,
        underArray,
        0.45,
        0.2 as Fraction,
        0.05 as Fraction,
      )
    const stacked = rasterTransferables({ ...raster(), planes: [plane(0.5), plane(1)] })
    expect(stacked).toHaveLength(3 + 24 + 24)
    expect(new Set(stacked).size).toBe(stacked.length)
  })
})

const polygon = (
  points: readonly (readonly [number, number])[],
  holes: Polygon2D['holes'] = [],
) => ({
  exterior: points.map(([x, y]) => ({ xM: x as Meters, yM: y as Meters })),
  holes,
})

// a raster whose under-array light is a given figure in each cell, the same every month
const fieldRaster = (value: (col: number, row: number) => number): DliRaster => {
  const field = Float32Array.from({ length: CELLS }, (_, i) =>
    value(i % COLS, Math.floor(i / COLS)),
  )
  return {
    ...raster(),
    annualUnderArrayMolM2Day: field,
    monthlyUnderArrayMolM2Day: byMonth(() => field),
  }
}

// the share of one cell of the test grid inside a footprint, as the footprint's own cells report it
const shareOf = (footprint: Polygon2D, col: number, row: number): number => {
  const { indices, shares } = cellSharesInPolygon(raster(), footprint)
  return shares[indices.indexOf(row * COLS + col)] ?? 0
}

describe('per-bed aggregation', () => {
  it('shares each cell by the part of it inside the footprint', () => {
    const whole = cellSharesInPolygon(raster(), square(2, 2, 3))
    expect(Array.from(whole.indices)).toEqual([18, 19, 20, 26, 27, 28, 34, 35, 36])
    expect(Array.from(whole.shares)).toEqual(Array.from({ length: 9 }, () => 1))

    // 2.25 to 4.25 across and 2.5 to 4.5 up, so three columns and three rows of cells
    const shifted = cellSharesInPolygon(
      raster(),
      polygon([
        [2.25, 2.5],
        [4.25, 2.5],
        [4.25, 4.5],
        [2.25, 4.5],
      ]),
    )
    expect(Array.from(shifted.indices)).toEqual([18, 19, 20, 26, 27, 28, 34, 35, 36])
    expect(Array.from(shifted.shares)).toEqual(
      [0.5, 1, 0.5].flatMap((up) => [0.75, 1, 0.25].map((across) => across * up)),
    )
  })

  /**
   * `cellSharesInPolygon` narrows its scan to the rows and columns the footprint's own bounding
   * box can reach before it clips a single cell. A brute-force pass over every cell in the grid,
   * which counts the points of a fine lattice in each cell that `pointInPolygon` puts inside, has
   * to agree with the shares for shapes inside the grid, one that hangs off its edge and one that
   * stands nowhere near it
   */
  it('agrees with a brute-force scan of every cell, on the grid, off its edge and clear of it', () => {
    const built = raster()
    const lattice = 64
    const bruteForce = (footprint: Polygon2D): number[] =>
      Array.from({ length: CELLS }, (_, cell) => {
        let inside = 0
        for (let j = 0; j < lattice; j += 1) {
          const yM = (Math.floor(cell / COLS) + (j + 0.5) / lattice) as Meters
          for (let i = 0; i < lattice; i += 1) {
            const xM = ((cell % COLS) + (i + 0.5) / lattice) as Meters
            if (pointInPolygon({ xM, yM }, footprint)) inside += 1
          }
        }
        return inside / lattice ** 2
      })
    const triangle = polygon([
      [1, 1],
      [6.3, 1.2],
      [1.4, 5.7],
    ])
    const notched = polygon([
      [0.7, 0.6],
      [6.4, 1.1],
      [3.2, 3.3],
      [6.1, 6.8],
      [1.2, 6.3],
    ])
    const holed = polygon(
      [
        [0.5, 0.5],
        [7.2, 0.9],
        [6.8, 7.4],
        [0.9, 6.9],
      ],
      [
        polygon([
          [2.2, 2.1],
          [5.6, 2.4],
          [4.9, 5.3],
        ]).exterior,
      ],
    )
    const hangingOffTheEdge = square(6.3, 5.6, 4)
    const whollyOffTheGrid = square(20, 20, 3)
    for (const [label, footprint] of [
      ['a square inside the grid', square(2, 2, 3)],
      ['a triangle inside the grid', triangle],
      ['a concave footprint', notched],
      ['a footprint with a hole', holed],
      ['a footprint hanging off the grid', hangingOffTheEdge],
      ['a footprint wholly off the grid', whollyOffTheGrid],
    ] as const) {
      const { indices, shares } = cellSharesInPolygon(built, footprint)
      const exact = new Array<number>(CELLS).fill(0)
      indices.forEach((index, i) => {
        exact[index] = shares[i] ?? 0
      })
      const sampled = bruteForce(footprint)
      for (let cell = 0; cell < CELLS; cell += 1) {
        expect(
          Math.abs((exact[cell] ?? 0) - (sampled[cell] ?? 0)),
          `${label}, cell ${cell}`,
        ).toBeLessThan(1 / 32)
      }
      expect(Array.from(indices), label).toEqual([...indices].sort((a, b) => a - b))
    }
    expect(cellSharesInPolygon(built, whollyOffTheGrid).indices).toHaveLength(0)
  })

  it("sums to the footprint's own area, run either way round, concave or with a hole", () => {
    const area = (footprint: Polygon2D): number =>
      cellSharesInPolygon(raster(), footprint).shares.reduce((total, share) => total + share, 0)
    const reversed = (footprint: Polygon2D): Polygon2D => ({
      exterior: [...footprint.exterior].reverse(),
      holes: footprint.holes.map((hole) => [...hole].reverse()),
    })
    const triangle = polygon([
      [1.3, 1.1],
      [6.3, 1.7],
      [2.4, 5.9],
    ])
    // a U whose notch is narrower than a cell, so that one cell holds a part of both its arms
    const notched = polygon([
      [1.2, 1.3],
      [4.8, 1.3],
      [4.8, 4.2],
      [2.8, 4.2],
      [2.8, 2.5],
      [2.2, 2.5],
      [2.2, 4.2],
      [1.2, 4.2],
    ])
    // the hole takes in the cells from 2 to 4 each way, which drop out altogether
    const holed: Polygon2D = { ...square(1, 1, 4), holes: [square(1.75, 1.75, 2.5).exterior] }
    for (const [label, footprint, expected] of [
      ['a triangle', triangle, 11.67],
      ['a concave footprint', notched, 3.6 * 2.9 - 0.6 * 1.7],
      ['a footprint with a hole', holed, 16 - 2.5 ** 2],
    ] as const) {
      expect(area(footprint), label).toBeCloseTo(expected, 9)
      expect(area(reversed(footprint)), `${label}, the other way round`).toBeCloseTo(expected, 9)
    }
    expect(shareOf(notched, 2, 3)).toBeCloseTo(0.4, 12)
    expect(cellSharesInPolygon(raster(), holed).indices).not.toContain(2 * COLS + 2)
  })

  /**
   * A bed a whole number of cells across, slid to any place on a field that varies linearly, has
   * to read the field's value at its own center: the two cells an edge crosses count by their
   * shares, so no offset moves a whole cell in or out
   */
  it("reads a linear field's value at the bed's center, wherever between the cells it lies", () => {
    const at2 = (xM: number, yM: number): number => 2 + 0.5 * xM + 0.25 * yM
    const built = fieldRaster((col, row) => at2(col + 0.5, row + 0.5))
    for (const dx of [0, 0.1, 0.25, 0.5, 0.73, 0.999]) {
      for (const dy of [0, 0.3, 0.5, 0.82]) {
        const bed = polygon([
          [1 + dx, 2 + dy],
          [4 + dx, 2 + dy],
          [4 + dx, 4 + dy],
          [1 + dx, 4 + dy],
        ])
        expect(
          bedLight(built, bedOn(bed)).annualMeanDliMolM2Day,
          `slid ${dx} by ${dy}`,
        ).toBeCloseTo(at2(2.5 + dx, 3 + dy), 6)
      }
    }
  })

  it('reads a bed narrower than a cell from the cells it covers the most of', () => {
    const built = fieldRaster((col) => (col === 2 ? 10 : 4))
    // 0.2 of each cell of column 2 and 0.1 of each cell of column 3, two rows of them
    const narrow = polygon([
      [2.8, 2],
      [3.1, 2],
      [3.1, 4],
      [2.8, 4],
    ])
    const light = bedLight(built, bedOn(narrow))
    expect(light.annualMeanDliMolM2Day).toBeCloseTo((0.2 * 10 + 0.1 * 4) / 0.3, 5)
    expect(light.monthlyMinDliMolM2Day[5]).toBe(10)
    expect(light.cellCount).toBe(2)
    expect(light.homogeneity.minOverMean).toBe(1)
  })

  it('summarizes a bed and its season', () => {
    const built = raster()
    const light = bedLight(built, bedOn(square(1, 1, 4)))
    expect(light.cellCount).toBe(16)
    expect(light.annualMeanDliMolM2Day).toBeGreaterThan(0)
    expect(light.homogeneity.minOverMean).toBeCloseTo(1, 6)
    expect(light.monthlyRsr[5]).toBeCloseTo(1 - 660_000 / 1_400_000, 5)

    const season = seasonLight(light, { startMonth: 4, endMonth: 9 }, 17 as MolPerM2Day)
    expect(season.cumulativeRsr).toBeCloseTo(light.monthlyRsr[5], 5)
    expect(season.meanDliMolM2Day).toBeGreaterThan(0)
    expect(season.minMonthlyDliMolM2Day).toBeLessThanOrEqual(season.maxMonthlyDliMolM2Day)

    // nothing has dimmed this bed, so the bake's own mean is the mean and the two shares agree
    expect(light.monthlyBakedMeanDliMolM2Day).toEqual(light.monthlyMeanDliMolM2Day)
    expect(season.bakedRsr).toBeCloseTo(season.cumulativeRsr, 9)

    // halving the mean, as the surroundings answer does, moves the total and leaves the baked share
    const dimmed = {
      ...light,
      monthlyMeanDliMolM2Day: byMonth(
        (month) => ((light.monthlyMeanDliMolM2Day[month] ?? 0) * 0.5) as MolPerM2Day,
      ),
    }
    const dimmedSeason = seasonLight(dimmed, { startMonth: 4, endMonth: 9 }, 17 as MolPerM2Day)
    expect(dimmedSeason.bakedRsr).toBeCloseTo(season.bakedRsr, 9)
    expect(dimmedSeason.cumulativeRsr).toBeGreaterThan(season.cumulativeRsr)
  })

  /**
   * The sky view factor is computed per cell, and a bed has to carry it, or no crop, no readout and
   * no sentence can reach it. It's the geometry that decides how much a bed loses to the sky at
   * night as well as how much diffuse light it gets by day
   */
  it('carries the sky view factor the bed cells already had onto the bed', () => {
    const built = dliRasterFromAccumulation(
      grid,
      accumulation(600_000, 320_000, 0.62),
      openSky,
      quality,
    )
    expect(bedLight(built, bedOn(square(1, 1, 4))).skyViewFactor).toBeCloseTo(0.62, 6)
  })

  it("reads the bed's mean on each plane above the ground, over that plane's own cells", () => {
    // a plane over part of the grid, two cells in from each side, at twice the column in every month
    const over: GridSpec = {
      extent: { minXM: 2 as Meters, minYM: 2 as Meters, maxXM: 6 as Meters, maxYM: 6 as Meters },
      cellSizeM: 1 as Meters,
      cols: 4,
      rows: 4,
    }
    const values = Float32Array.from({ length: 16 }, (_, i) => 2 * (i % 4))
    const built: DliRaster = {
      ...raster(),
      planes: [
        { heightM: 0.5 as Meters, grid: over, monthlyUnderArrayMolM2Day: byMonth(() => values) },
      ],
    }
    // cells 1 and 2 of the plane across, so 2 and 4, the same share of each
    const light = bedLight(built, bedOn(square(3, 3, 2)))
    expect(light.raisedHeightM).toBe(0.35 as Meters)
    expect(light.atHeights.map((at) => at.heightM)).toEqual([0.5 as Meters])
    expect(light.atHeights[0]?.monthlyMeanDliMolM2Day).toEqual(byMonth(() => 3 as MolPerM2Day))
    expect(light.atHeights[0]?.monthlyBakedMeanDliMolM2Day).toEqual(
      light.atHeights[0]?.monthlyMeanDliMolM2Day as ByMonth<MolPerM2Day>,
    )
    // the ground's figures are the ground's
    expect(light.monthlyMeanDliMolM2Day).toEqual(
      bedLight(raster(), bedOn(square(3, 3, 2))).monthlyMeanDliMolM2Day,
    )
    expect(bedLight(raster(), bedOn(square(3, 3, 2))).atHeights).toEqual([])
  })

  it('reports homogeneity from the spread of cell values', () => {
    const whole = Float64Array.of(1, 1, 1)
    expect(homogeneity(Float32Array.from([10, 10, 10]), whole).coefficientOfVariation).toBeCloseTo(
      0,
      9,
    )
    const mixed = homogeneity(Float32Array.from([5, 10, 15]), whole)
    expect(mixed.minOverMean).toBeCloseTo(0.5, 6)
    expect(mixed.coefficientOfVariation).toBeGreaterThan(0.3)
    // a cell a quarter inside counts a quarter in the mean, 9, and not at all as the darkest
    const edged = homogeneity(Float32Array.from([5, 15, 1]), Float64Array.of(1, 1, 0.25))
    expect(edged.minOverMean).toBeCloseTo(5 / 9, 6)
  })
})

const array = (clearanceM: number, nameplateKw: number): PvArray => ({
  id: arrayId('array-1'),
  label: 'Row array',
  geometry: {
    collectorWidthM: 2 as Meters,
    pitchM: 6 as Meters,
    rowLengthM: 20 as Meters,
    rowCount: 3,
    modulesPerRow: 10,
    clearanceHeightM: clearanceM as Meters,
    rowAzimuthDeg: 180 as Degrees,
    originM: { xM: 4 as Meters, yM: 4 as Meters },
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
    groundCoverRatio: 0.333 as Fraction,
    projectedGroundCoverRatio: 0.302 as Fraction,
    maxHeightM: 3 as Meters,
    nameplateDcKw: nameplateKw as KilowattsDc,
    nameplateAcKw: (nameplateKw / 1.2) as KilowattsAc,
  },
})

const plot = (clearanceM: number, nameplateKw: number): GardenPlot => ({
  id: plotId('plot-1'),
  groundCover: DEFAULT_GROUND_COVER,
  siteId: siteId('site-1'),
  label: 'Test plot',
  boundary: square(0, 0, 8),
  northOffsetDeg: 0 as Degrees,
  originOffsetM: { xM: 0 as Meters, yM: 0 as Meters },
  obstructions: [],
  beds: [
    {
      id: bedId('bed-1'),
      label: 'Bed 1',
      footprint: square(1, 1, 4),
      areaM2: 16 as SquareMeters,
      soil: {
        phUnits: 6.5,
        textureClass: 'loam',
        drainage: 'well',
        effectiveDepthM: 0.6 as Meters,
        organicMatterFraction: 0.04 as Fraction,
        sourceId: 'user',
      },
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
  arrays: [array(clearanceM, nameplateKw)],
})

describe('MA SMART compliance', () => {
  const window = { startMonth: 4, endMonth: 9 }

  it('passes a compliant design and reports it as not a determination', () => {
    const check = checkMassachusettsSmart({
      plot: plot(2.5, 12),
      raster: compliantRaster(),
      growingWindow: window,
    })
    expect(check.overall).toBe('meets-expedited-parameters')
    expect(check.isDetermination).toBe(false)
    expect(check.regime.verifiability).toBe('estimate-only')
  })

  it('fails when any square foot drops below 50% of open-sky light', () => {
    const dark = dliRasterFromAccumulation(
      grid,
      accumulation(200_000, 150_000, 0.4),
      openSky,
      quality,
    )
    const check = checkMassachusettsSmart({
      plot: plot(2.5, 12),
      raster: dark,
      growingWindow: window,
    })
    const sunlight = check.results.find((result) => result.criterion.key === 'sunlight-everywhere')
    expect(sunlight?.outcome).toBe('approximate')
    expect(check.overall).toBe('requires-exception-request')
  })

  it("names the step the rule's hours were summed at, which is the bake's own", () => {
    const windowed = (result: AccumulationResult): AccumulationResult => ({
      ...result,
      windowWhPerM2: [new Float32Array(CELLS).fill(1000)],
    })
    for (const [substepsPerHour, minutes] of [
      [4, 15],
      [12, 5],
    ] as const) {
      const check = checkMassachusettsSmart({
        plot: plot(2.5, 12),
        raster: dliRasterFromAccumulation(
          grid,
          windowed(accumulation(200_000, 150_000, 0.4)),
          windowed(openSky),
          { ...quality, substepsPerHour },
          [{ spec: MA_GROWING_SEASON_HOURS, dayCount: 245 }],
        ),
        growingWindow: window,
      })
      expect(JSON.stringify(check.results)).toContain(`every ${minutes} minutes on the local clock`)
    }
  })

  it('enforces the 8 ft fixed clearance and the DC nameplate ceiling', () => {
    const low = checkMassachusettsSmart({
      plot: plot(2.0, 12),
      raster: compliantRaster(),
      growingWindow: window,
    })
    expect(
      low.results.some((r) => r.criterion.key.startsWith('clearance:') && r.outcome === 'misses'),
    ).toBe(true)
    const big = checkMassachusettsSmart({
      plot: plot(2.5, 9000),
      raster: compliantRaster(),
      growingWindow: window,
    })
    expect(
      big.results.some((r) => r.criterion.key === 'nameplate-dc' && r.outcome === 'misses'),
    ).toBe(true)
  })

  it('reports every other regime as an estimate that needs field agronomy', () => {
    const checks = checkAllRegimes({ plot: plot(2.5, 12), raster: raster(), growingWindow: window })
    expect(checks).toHaveLength(5)
    for (const check of checks.filter((c) => c.regime.id !== 'us-ma-smart')) {
      expect(check.regime.verifiability).toBe('estimate-only')
      expect(check.overall).toBe('indeterminate')
      expect(check.isDetermination).toBe(false)
      const result = check.results[0]
      expect(result?.outcome).toBe('estimate')
      if (result?.outcome === 'estimate') {
        expect(result.requiresFieldAgronomy).toBe(true)
        expect(result.estimated.dominantSource).toBe('crop-response')
        expect(result.estimated.interval.lower).toBeLessThanOrEqual(result.estimated.interval.upper)
      }
    }
  })
})

describe('month helpers', () => {
  it('builds a twelve-element tuple', () => {
    expect(byMonth((month) => month)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11])
  })
})
