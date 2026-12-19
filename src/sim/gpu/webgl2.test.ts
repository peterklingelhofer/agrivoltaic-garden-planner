import { describe, expect, it } from 'bun:test'
import type { AccumulationRequest } from '../backend'
import { createCpuReferenceBackend } from '../cpu'
import { houseQuads, treeQuads } from '../obstruction'
import { patchWeightsOfSkies } from '../skydome'
import { sunUnitVector } from '../solar'
import { buildDirections, createWebgl2Backend, drawSpan, isWebgl2Available } from './webgl2'
import type { Extent2D, GridSpec, Vec3M } from '../../types/geo'
import type { Obstruction } from '../../types/garden'
import type { PanelPolygon } from '../../types/pv'
import type { CumulativeSky, SkyPatch, SunDirectionBin } from '../../types/weather'
import { arrayId, obstructionId, panelId } from '../../types/ids'
import { degrees, epochMillis, fraction, meters } from '../../types/units'

const GRID: GridSpec = {
  extent: {
    minXM: meters(-4.8),
    minYM: meters(-4.8),
    maxXM: meters(4.8),
    maxYM: meters(4.8),
  } satisfies Extent2D,
  cellSizeM: meters(0.3),
  cols: 32,
  rows: 32,
}

const panelQuad = (
  originXM: number,
  originYM: number,
  widthM: number,
  slantWidthM: number,
  tiltDeg: number,
  clearanceM: number,
): readonly Vec3M[] => {
  const tiltRad = (tiltDeg * Math.PI) / 180
  const lowZ = clearanceM
  const highY = originYM + slantWidthM * Math.cos(tiltRad)
  const highZ = clearanceM + slantWidthM * Math.sin(tiltRad)
  return [
    { xM: meters(originXM), yM: meters(originYM), zM: meters(lowZ) },
    { xM: meters(originXM + widthM), yM: meters(originYM), zM: meters(lowZ) },
    { xM: meters(originXM + widthM), yM: meters(highY), zM: meters(highZ) },
    { xM: meters(originXM), yM: meters(highY), zM: meters(highZ) },
  ]
}

// 2 rows x 2 modules, matching the layout the closure test is asked to cover
const PANELS: readonly PanelPolygon[] = [
  [-3, -2.5],
  [1, -2.5],
  [-3, 0.5],
  [1, 0.5],
].map(([originX, originY], i) => {
  const vertices = panelQuad(originX ?? 0, originY ?? 0, 1.6, 1.8, 20, 2)
  return {
    id: panelId(`panel-${i}`),
    arrayId: arrayId('array-1'),
    rowIndex: Math.floor(i / 2),
    columnIndex: i % 2,
    corners: { vertices },
    normal: { x: 0, y: -Math.sin((20 * Math.PI) / 180), z: Math.cos((20 * Math.PI) / 180) },
    tiltDeg: degrees(20),
    surfaceAzimuthDeg: degrees(180),
    atUtcMillis: epochMillis(0),
  }
})

// a wall for the closure test to cover, standing clear of the panels above
const HOUSE: Obstruction = {
  id: obstructionId('house-1'),
  kind: 'house',
  label: 'Test house',
  footprint: {
    exterior: [
      { xM: meters(1.5), yM: meters(-4) },
      { xM: meters(3.5), yM: meters(-4) },
      { xM: meters(3.5), yM: meters(-2) },
      { xM: meters(1.5), yM: meters(-2) },
    ],
    holes: [],
  },
  heightM: meters(3),
}

// a crown for the closure test's seasonal path, standing clear of the house and the panels
const CROWN: Obstruction = {
  id: obstructionId('tree-1'),
  kind: 'tree',
  label: 'Test crown',
  footprint: {
    exterior: [
      { xM: meters(-4.5), yM: meters(2) },
      { xM: meters(-2.5), yM: meters(2) },
      { xM: meters(-2.5), yM: meters(4) },
      { xM: meters(-4.5), yM: meters(4) },
    ],
    holes: [],
  },
  crownBaseM: meters(2),
  heightM: meters(4),
  evergreen: false,
  transmittance: fraction(0.2),
  leaflessTransmittance: fraction(0.6),
}

const SUN_DIRECTIONS: readonly SunDirectionBin[] = [15, 30, 45, 60, 75].map((altitude, i) => {
  const azimuth = [150, 165, 180, 195, 210][i] ?? 180
  const dir = sunUnitVector(degrees(altitude), degrees(azimuth))
  return { x: dir.x, y: dir.y, z: dir.z, beamWeightWhPerM2: 200 + i * 40 }
})

const SKY_PATCHES: readonly SkyPatch[] = [-10, 15, 35, 55, 75, 90].map((altitude, i) => ({
  index: i,
  altitudeDeg: degrees(altitude),
  azimuthDeg: degrees((i * 60) % 360),
  solidAngleSr: 0.35,
  cumulativeRadianceWhPerM2: 40 + i * 15,
}))

const buildSky = (monthScale: number): CumulativeSky => ({
  subdivision: 'tregenza-mf1',
  patches: SKY_PATCHES.map((patch) => ({
    ...patch,
    cumulativeRadianceWhPerM2: patch.cumulativeRadianceWhPerM2 * monthScale,
  })),
  sunDirections: SUN_DIRECTIONS.map((bin) => ({
    ...bin,
    beamWeightWhPerM2: bin.beamWeightWhPerM2 * monthScale,
  })),
  substepsPerHour: 4,
  binningDeg: degrees(2),
})

const MONTHLY_SKIES = Array.from({ length: 12 }, (_unused, month) => buildSky(0.5 + month / 24))
const STATIC_PANELS = [...PANELS, ...houseQuads(HOUSE), ...treeQuads(CROWN)]

const REQUEST: AccumulationRequest = {
  grid: GRID,
  panels: STATIC_PANELS,
  sky: buildSky(1),
  monthlySkies: MONTHLY_SKIES,
  windowSkies: [],
  // half the months leafless, so the closure test exercises the seasonal path (uSeasonal = 1) where
  // a browser runs it
  leafOnMonths: Array.from({ length: 12 }, (_unused, month) => month % 2 === 0),
  beamPanels: null,
  poseGroups: [
    {
      panels: STATIC_PANELS,
      weights: patchWeightsOfSkies(buildSky(1), MONTHLY_SKIES, []),
      carriesSkyViewFactor: true,
    },
  ],
  passesPerFrame: 4,
  frameBudgetMs: 8,
}

// the directions above the horizon: five sun bins, and every patch but the one at -10 degrees
const BEAM_COUNT = SUN_DIRECTIONS.length
const PATCH_COUNT = SKY_PATCHES.filter((patch) => patch.altitudeDeg > 0).length

describe('drawSpan', () => {
  const one = [PANELS[0] as unknown as AccumulationRequest['panels'][number]]
  const other = [PANELS[1] as unknown as AccumulationRequest['panels'][number]]
  const directionsOn = (
    ...runs: readonly (readonly [AccumulationRequest['panels'] | null, number])[]
  ) => runs.flatMap(([panels, count]) => Array.from({ length: count }, () => ({ panels })))

  it('draws the run that holds one panels array, up to maxDraw and the batch, and never less than one', () => {
    const directions = directionsOn([one, 20])
    expect(drawSpan(directions, 0, 20, 8)).toBe(8)
    expect(drawSpan(directions, 16, 4, 8)).toBe(4)
    expect(drawSpan(directions, 0, 3, 8)).toBe(3)
    expect(drawSpan(directions, 0, 0, 8)).toBe(1)
    expect(drawSpan(directionsOn([one, 1]), 0, 500, 8)).toBe(1)
  })

  it('ends a draw where the panels array changes, since a draw is cast against one', () => {
    const directions = directionsOn([one, 5], [other, 4], [null, 3])
    expect(drawSpan(directions, 0, 12, 100)).toBe(5)
    expect(drawSpan(directions, 5, 7, 100)).toBe(4)
    expect(drawSpan(directions, 9, 3, 100)).toBe(3)
    // the same panels in two arrays are two poses, which is how a beam bin of its own reads
    expect(drawSpan(directionsOn([one, 1], [[...one], 1]), 0, 2, 100)).toBe(1)
  })

  it('holds null runs together too, which is every direction of a fixed plot', () => {
    expect(drawSpan(directionsOn([null, 50]), 0, 50, 128)).toBe(50)
    expect(drawSpan(directionsOn([null, 50]), 0, 50, 10)).toBe(10)
  })
})

describe('buildDirections', () => {
  it('lists a fixed plot as it always was: the beam bins, then the patches, all on request.panels', () => {
    const directions = buildDirections(REQUEST)
    expect(directions).toHaveLength(BEAM_COUNT + PATCH_COUNT)
    expect(directions.every((direction) => direction.panels === null)).toBe(true)
    expect(directions.slice(0, BEAM_COUNT).every((direction) => direction.isBeam === 1)).toBe(true)
    const patches = directions.slice(BEAM_COUNT)
    expect(patches.every((direction) => direction.isBeam === 0)).toBe(true)
    // each patch carries its own weights, in the order of the sky, and the one below the horizon is gone
    const above = SKY_PATCHES.map((patch, i) => ({ patch, i })).filter(
      ({ patch }) => patch.altitudeDeg > 0,
    )
    above.forEach(({ patch, i }, k) => {
      const direction = patches[k]
      const expectedDirection = sunUnitVector(patch.altitudeDeg, patch.azimuthDeg)
      expect(direction?.x).toBe(expectedDirection.x)
      expect(direction?.y).toBe(expectedDirection.y)
      expect(direction?.z).toBe(expectedDirection.z)
      expect(direction?.annualWeight).toBe(patch.cumulativeRadianceWhPerM2)
      expect(direction?.svfWeight).toBe(
        (Math.sin((patch.altitudeDeg * Math.PI) / 180) * patch.solidAngleSr) / Math.PI,
      )
      expect(direction?.monthly).toEqual(
        MONTHLY_SKIES.map((month) => month.patches[i]?.cumulativeRadianceWhPerM2 ?? 0),
      )
    })
  })

  it("casts each pose group's patches against its own panels, which the whole group shares", () => {
    const second = STATIC_PANELS.slice(1)
    const third = STATIC_PANELS.slice(2)
    // a group's share of the year: its own annual weights, and each month's scaled the same way
    const weightsOf = (share: number) =>
      patchWeightsOfSkies(
        buildSky(share),
        Array.from({ length: 12 }, (_unused, month) => buildSky(share * (0.5 + month / 24))),
        [],
      )
    const request: AccumulationRequest = {
      ...REQUEST,
      poseGroups: [
        { panels: STATIC_PANELS, weights: weightsOf(0.5), carriesSkyViewFactor: false },
        { panels: second, weights: weightsOf(0.3), carriesSkyViewFactor: true },
        { panels: third, weights: weightsOf(0.2), carriesSkyViewFactor: false },
      ],
    }
    const directions = buildDirections(request)
    expect(directions).toHaveLength(BEAM_COUNT + 3 * PATCH_COUNT)
    const group = (index: number) =>
      directions.slice(BEAM_COUNT + index * PATCH_COUNT, BEAM_COUNT + (index + 1) * PATCH_COUNT)
    // a group posed as request.panels holds null, the others the one array of their own
    expect(group(0).every((direction) => direction.panels === null)).toBe(true)
    expect(group(1).every((direction) => direction.panels === second)).toBe(true)
    expect(group(2).every((direction) => direction.panels === third)).toBe(true)
    // so a run of PATCH_COUNT directions is one draw, and the next group starts another
    expect(drawSpan(directions, BEAM_COUNT, directions.length, 1000)).toBe(PATCH_COUNT)
    expect(drawSpan(directions, BEAM_COUNT + PATCH_COUNT, directions.length, 1000)).toBe(
      PATCH_COUNT,
    )
    // the weights are each group's own, half, three tenths and a fifth of the year's
    const annual = (index: number) => group(index).map((direction) => direction.annualWeight)
    const patchWeights = SKY_PATCHES.filter((patch) => patch.altitudeDeg > 0).map(
      (patch) => patch.cumulativeRadianceWhPerM2,
    )
    expect(annual(0)).toEqual(patchWeights.map((weight) => weight * 0.5))
    expect(annual(1)).toEqual(patchWeights.map((weight) => weight * 0.3))
    expect(annual(2)).toEqual(patchWeights.map((weight) => weight * 0.2))
    expect(group(0)[0]?.monthly[11]).toBeCloseTo(
      0.5 * (SKY_PATCHES[1]?.cumulativeRadianceWhPerM2 ?? 0) * (0.5 + 11 / 24),
      9,
    )
    // the sky view factor is built once: only the group that carries it holds a weight for it
    expect(group(0).every((direction) => direction.svfWeight === 0)).toBe(true)
    expect(group(1).every((direction) => direction.svfWeight > 0)).toBe(true)
    expect(group(2).every((direction) => direction.svfWeight === 0)).toBe(true)
  })

  it('keeps each beam bin on a pose of its own ahead of the groups, as a tracking plot has it', () => {
    const poses = SUN_DIRECTIONS.map(() => [...STATIC_PANELS])
    const directions = buildDirections({
      ...REQUEST,
      beamPanels: (index) => poses[index] ?? STATIC_PANELS,
    })
    const beams = directions.slice(0, BEAM_COUNT)
    for (const [j, direction] of beams.entries()) expect(direction.panels).toBe(poses[j])
    // a bin to itself is a draw to itself, and the groups' patches after it are one run
    expect(drawSpan(directions, 0, directions.length, 1000)).toBe(1)
    expect(drawSpan(directions, BEAM_COUNT - 1, directions.length, 1000)).toBe(1)
    expect(drawSpan(directions, BEAM_COUNT, directions.length, 1000)).toBe(PATCH_COUNT)
  })

  it('carries the window weight of each group, the first time window being the one the shader holds', () => {
    const window = buildSky(0.25)
    const request: AccumulationRequest = {
      ...REQUEST,
      windowSkies: [window],
      poseGroups: [
        {
          panels: STATIC_PANELS,
          weights: patchWeightsOfSkies(buildSky(1), MONTHLY_SKIES, [window]),
          carriesSkyViewFactor: true,
        },
      ],
    }
    const patches = buildDirections(request).slice(BEAM_COUNT)
    const expected = window.patches
      .filter((patch) => patch.altitudeDeg > 0)
      .map((patch) => patch.cumulativeRadianceWhPerM2)
    expect(patches.map((direction) => direction.windowWeight)).toEqual(expected)
  })
})

describe('isWebgl2Available', () => {
  it("returns false without throwing outside a browser, where there's no canvas to ask", () => {
    expect(() => isWebgl2Available()).not.toThrow()
    expect(isWebgl2Available()).toBe(false)
  })
})

describe('createWebgl2Backend', () => {
  it('is safe to call without OffscreenCanvas and reports unavailable', async () => {
    const canvas =
      typeof OffscreenCanvas === 'undefined'
        ? (undefined as unknown as OffscreenCanvas)
        : new OffscreenCanvas(1, 1)
    const backend = createWebgl2Backend(canvas)
    expect(backend.available).toBe(false)
    await expect(backend.accumulate(REQUEST, () => {})).rejects.toThrow()
  })
})

// exercised for real by the Playwright functional project, which runs with --use-gl=angle
describe.skipIf(!isWebgl2Available())('webgl2 vs cpu-reference DLI closure', () => {
  it('agrees with the CPU oracle within tolerance on every cell', async () => {
    const cpuResult = await createCpuReferenceBackend().accumulate(REQUEST, () => {})
    const gpuBackend = createWebgl2Backend(new OffscreenCanvas(1, 1))
    expect(gpuBackend.available).toBe(true)
    const gpuResult = await gpuBackend.accumulate(REQUEST, () => {})
    gpuBackend.dispose()

    const closeEnough = (a: number, b: number): boolean => {
      const diff = Math.abs(a - b)
      const rel = diff / Math.max(Math.abs(a), Math.abs(b), 1e-9)
      return diff < 1e-4 || rel < 1e-3
    }

    const compare = (a: Float32Array, b: Float32Array, label: string): void => {
      for (let i = 0; i < a.length; i += 1) {
        expect(closeEnough(a[i] ?? 0, b[i] ?? 0), `${label}[${i}]`).toBe(true)
      }
    }

    compare(cpuResult.beamWhPerM2, gpuResult.beamWhPerM2, 'beamWhPerM2')
    compare(cpuResult.diffuseWhPerM2, gpuResult.diffuseWhPerM2, 'diffuseWhPerM2')
    compare(cpuResult.skyViewFactor, gpuResult.skyViewFactor, 'skyViewFactor')
    for (let m = 0; m < 12; m += 1) {
      const cpuBeam = cpuResult.monthlyBeamWhPerM2[m]
      const gpuBeam = gpuResult.monthlyBeamWhPerM2[m]
      const cpuDiffuse = cpuResult.monthlyDiffuseWhPerM2[m]
      const gpuDiffuse = gpuResult.monthlyDiffuseWhPerM2[m]
      if (cpuBeam !== undefined && gpuBeam !== undefined)
        compare(cpuBeam, gpuBeam, `monthlyBeam[${m}]`)
      if (cpuDiffuse !== undefined && gpuDiffuse !== undefined) {
        compare(cpuDiffuse, gpuDiffuse, `monthlyDiffuse[${m}]`)
      }
    }
  })
})
