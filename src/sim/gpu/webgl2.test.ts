import { describe, expect, it } from 'bun:test'
import type { AccumulationRequest, CastPlane, PlaneAccumulation, SkyPoseGroup } from '../backend'
import { createCpuReferenceBackend } from '../cpu'
import { gridForExtent } from '../geometry'
import { houseQuads, treeQuads } from '../obstruction'
import { patchWeightsOfSkies } from '../skydome'
import { sunUnitVector } from '../solar'
import {
  buildCellTextureData,
  buildDirections,
  buildPanelTextureData,
  createWebgl2Backend,
  isWebgl2Available,
} from './webgl2'
import type { Extent2D, GridSpec, UnitVec3, Vec3M } from '../../types/geo'
import type { Obstruction } from '../../types/garden'
import type { Occluder, PanelPolygon } from '../../types/pv'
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

const GROUP: SkyPoseGroup = {
  panels: STATIC_PANELS,
  weights: patchWeightsOfSkies(buildSky(1), MONTHLY_SKIES, []),
  carriesSkyViewFactor: true,
}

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
  poseGroups: [GROUP],
  passesPerFrame: 4,
  frameBudgetMs: 8,
}

// the directions above the horizon: five sun bins, and every patch but the one at -10 degrees
const BEAM_COUNT = SUN_DIRECTIONS.length
const PATCH_COUNT = SKY_PATCHES.filter((patch) => patch.altitudeDeg > 0).length

const runsOf = (request: AccumulationRequest) => [...buildDirections(request)]

describe('buildDirections', () => {
  it('lists a fixed plot as two runs on request.panels: the beam bins, then the patches', () => {
    const runs = runsOf(REQUEST)
    expect(runs.map((run) => run.panels)).toEqual([null, null])
    expect(runs.map((run) => run.directions.length)).toEqual([BEAM_COUNT, PATCH_COUNT])
    const [beams, patches] = runs.map((run) => run.directions)
    expect(beams!.every((direction) => direction.isBeam === 1)).toBe(true)
    expect(patches!.every((direction) => direction.isBeam === 0)).toBe(true)
    // each patch carries its own weights, in the order of the sky, and the one below the horizon is gone
    const above = SKY_PATCHES.map((patch, i) => ({ patch, i })).filter(
      ({ patch }) => patch.altitudeDeg > 0,
    )
    above.forEach(({ patch, i }, k) => {
      const direction = patches![k]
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

  it("casts each pose group's patches as a run against its own panels", () => {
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
    const [, ...groups] = runsOf(request)
    expect(groups.map((run) => run.directions.length)).toEqual(Array(3).fill(PATCH_COUNT))
    // a group posed as request.panels holds null, the others the one array of their own
    expect(groups[0]?.panels).toBeNull()
    expect(groups[1]?.panels).toBe(second)
    expect(groups[2]?.panels).toBe(third)
    // the weights are each group's own, half, three tenths and a fifth of the year's
    const group = (index: number) => groups[index]?.directions ?? []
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
    const runs = runsOf({ ...REQUEST, beamPanels: (index) => poses[index] ?? STATIC_PANELS })
    const beams = runs.slice(0, BEAM_COUNT)
    for (const [j, run] of beams.entries()) expect(run.panels).toBe(poses[j])
    expect(runs.map((run) => run.directions.length)).toEqual([
      ...Array(BEAM_COUNT).fill(1),
      PATCH_COUNT,
    ])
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
    const patches = runsOf(request)[1]?.directions ?? []
    const expected = window.patches
      .filter((patch) => patch.altitudeDeg > 0)
      .map((patch) => patch.cumulativeRadianceWhPerM2)
    expect(patches.map((direction) => direction.windowWeight)).toEqual(expected)
  })

  it('has no beam run for a year with no beam', () => {
    const dark = (sky: CumulativeSky): CumulativeSky => ({ ...sky, sunDirections: [] })
    const runs = runsOf({
      ...REQUEST,
      sky: dark(REQUEST.sky),
      monthlySkies: MONTHLY_SKIES.map(dark),
    })
    expect(runs.map((run) => run.directions.length)).toEqual([PATCH_COUNT])
  })
})

/**
 * A WebGL2 context that runs nothing and records the bake's batches, each a list of draws as
 * [directions, panels bound]. It can drop the context as a reset GPU does, after the first fence
 * or in the readback
 */
const recordingCanvas = (maxTextureSize: number, losing?: 'fence' | 'readback') => {
  const batches: [number, number][][] = [[]]
  let directions = 0
  let panels = 0
  let reads = 0
  let lost = false
  let polls = 0
  const answers: Record<string, unknown> = {
    getParameter: (name: string) => (name === 'MAX_TEXTURE_SIZE' ? maxTextureSize : 8),
    checkFramebufferStatus: () => 'FRAMEBUFFER_COMPLETE',
    getUniformLocation: (_program: unknown, name: string) => name,
    uniform1i: (name: string, value: number) => {
      if (name === 'uDirCount') directions = value
      if (name === 'uPanelCount') panels = value
    },
    drawArrays: () => batches.at(-1)?.push([directions, panels]),
    fenceSync: () => {
      batches.push([])
      const sync = lost ? null : {}
      if (losing === 'fence') lost = true
      return sync
    },
    getSyncParameter: () => {
      if (!lost) return 'SIGNALED'
      // a lost context answers null for as long as it's asked, so this gives up for the test
      polls += 1
      if (polls > 100) throw new Error('a fence of a lost context was still being polled')
      return null
    },
    // each value read back says which one of the cast's it is
    readPixels: (...args: unknown[]) => {
      const into = args.at(-1) as Float32Array
      for (let i = 0; i < into.length; i += 1) into[i] = i
      reads += 1
      // seven attachments are read, so this drops the context at the last of them
      if (losing === 'readback' && reads === 7) lost = true
    },
    isContextLost: () => lost,
  }
  // every other call answers with an object, and every constant with its own name
  const gl = new Proxy(answers, {
    get: (target, key: string) =>
      key in target ? target[key] : /^[A-Z0-9_]+$/.test(key) ? key : () => ({}),
  })
  return { canvas: { getContext: () => gl } as unknown as OffscreenCanvas, batches }
}

describe('the draws of a webgl2 bake', () => {
  const whole = STATIC_PANELS.length
  const posed = (panels: readonly Occluder[]) => ({ ...GROUP, panels })
  // five beam bins and three groups of five patches, the last two on fewer panels
  const request: AccumulationRequest = {
    ...REQUEST,
    poseGroups: [
      posed(STATIC_PANELS),
      posed(STATIC_PANELS.slice(1)),
      posed(STATIC_PANELS.slice(2)),
    ],
  }
  const batchesOf = async (asked: AccumulationRequest) => {
    const { canvas, batches } = recordingCanvas(3)
    await createWebgl2Backend(canvas).accumulate(asked, () => {})
    // the list after the last fence holds no draws, and every one before it is a batch
    return batches.slice(0, -1)
  }
  const batchesAt = (passesPerFrame: number) => batchesOf({ ...request, passesPerFrame })

  it('takes each run in draws of at most maxDraw, in batches that round to the aim', async () => {
    expect(await batchesAt(7)).toEqual([
      [
        [3, whole],
        [2, whole],
        [3, whole],
      ],
      [
        [2, whole],
        [3, whole - 1],
        [2, whole - 1],
      ],
      [
        [3, whole - 2],
        [2, whole - 2],
      ],
    ])
    // a draw past the aim still goes out, alone. Four batches go before a fence is measured
    expect((await batchesAt(1)).slice(0, 4)).toEqual([
      [[3, whole]],
      [[2, whole]],
      [[3, whole]],
      [[2, whole]],
    ])
  })

  it('aims a batch at the frame budget once a fence has measured what a direction costs', async () => {
    // 45 directions, of which the four batches before the first measure take 30
    const batches = await batchesOf({
      ...request,
      poseGroups: Array.from({ length: 8 }, () => posed(STATIC_PANELS)),
      passesPerFrame: 7,
      frameBudgetMs: 1e9,
    })
    expect(batches).toHaveLength(5)
    expect(batches[4]?.reduce((sum, [directions]) => sum + directions, 0)).toBe(15)
  })

  it.each(['fence', 'readback'] as const)(
    'ends a bake whose context is lost at the %s',
    async (losing) => {
      const backend = createWebgl2Backend(recordingCanvas(3, losing).canvas)
      await expect(backend.accumulate(request, () => {})).rejects.toThrow(
        'the graphics processor was reset',
      )
    },
  )

  const planes: readonly CastPlane[] = [
    { heightM: meters(0.5), grid: { ...GRID, cols: 3, rows: 2 } },
    { heightM: meters(1.5), grid: { ...GRID, cols: 2, rows: 2 } },
  ]

  it('draws each direction once for a ground and its planes, and again for planes that do not fit', async () => {
    const drawn = async (asked: AccumulationRequest) =>
      (await batchesOf(asked)).flat().reduce((sum, [directions]) => sum + directions, 0)
    // the largest ground grid there is, which fills a cast by itself
    const largest = gridForExtent(
      { minXM: meters(0), minYM: meters(0), maxXM: meters(2000), maxYM: meters(2000) },
      meters(1),
    )
    // five beam bins and three groups of five patches
    expect(await drawn({ ...request, above: planes })).toBe(20)
    expect(await drawn({ ...request, grid: largest })).toBe(20)
    expect(await drawn({ ...request, grid: largest, above: planes })).toBe(40)
  })

  it('reads each plane out of the cells of its cast, the time window at the ground alone', async () => {
    const { canvas } = recordingCanvas(3)
    const result = await createWebgl2Backend(canvas).accumulate(
      { ...request, windowSkies: [buildSky(1)], above: planes },
      () => {},
    )
    expect(result.windowWhPerM2).toHaveLength(1)
    expect(result.above.map((plane) => plane.windowWhPerM2)).toEqual([[], []])
    expect(result.above.map((plane) => plane.beamWhPerM2.length)).toEqual([6, 4])
    // four values a cell, and a plane's cells start where the ones before them end
    const [low, high] = result.above
    expect(low?.beamWhPerM2[0]).toBe(1024 * 4)
    expect(low?.monthlyDiffuseWhPerM2[1]?.[5]).toBe((1024 + 5) * 4 + 3)
    expect(high?.skyViewFactor[3]).toBe((1024 + 6 + 3) * 4 + 2)
    expect(high?.monthlyBeamWhPerM2[11]?.[0]).toBe((1024 + 6) * 4 + 2)
  })
})

describe('buildCellTextureData', () => {
  // cells a meter wide, so every center is exact
  const gridAt = (minXM: number, minYM: number, cols: number, rows: number): GridSpec => ({
    extent: {
      minXM: meters(minXM),
      minYM: meters(minYM),
      maxXM: meters(minXM + cols),
      maxYM: meters(minYM + rows),
    },
    cellSizeM: meters(1),
    cols,
    rows,
  })
  const texels = ({ data }: { data: Float32Array }): number[][] =>
    Array.from({ length: data.length / 4 }, (_unused, i) =>
      Array.from(data.subarray(4 * i, 4 * i + 4)),
    )

  it('lays one grid out in its own shape, taller than wide or not, a cell center a texel', () => {
    const built = buildCellTextureData([{ heightM: meters(0), grid: gridAt(-1, 2, 2, 3) }])
    expect([built.width, built.height]).toEqual([2, 3])
    expect(texels(built)).toEqual([
      [-0.5, 2.5, 0, 0],
      [0.5, 2.5, 0, 0],
      [-0.5, 3.5, 0, 0],
      [0.5, 3.5, 0, 0],
      [-0.5, 4.5, 0, 0],
      [0.5, 4.5, 0, 0],
    ])
  })

  it('lays a ground and two planes one after another, and leaves the cells left over empty', () => {
    const built = buildCellTextureData([
      { heightM: meters(0), grid: gridAt(0, 0, 4, 2) },
      { heightM: meters(0.5), grid: gridAt(10, 20, 3, 1) },
      { heightM: meters(1.5), grid: gridAt(30, 40, 1, 3) },
    ])
    expect([built.width, built.height]).toEqual([4, 4])
    expect(texels(built)).toEqual([
      [0.5, 0.5, 0, 0],
      [1.5, 0.5, 0, 0],
      [2.5, 0.5, 0, 0],
      [3.5, 0.5, 0, 0],
      [0.5, 1.5, 0, 0],
      [1.5, 1.5, 0, 0],
      [2.5, 1.5, 0, 0],
      [3.5, 1.5, 0, 0],
      [10.5, 20.5, 0.5, 0],
      [11.5, 20.5, 0.5, 0],
      [12.5, 20.5, 0.5, 0],
      [30.5, 40.5, 1.5, 0],
      [30.5, 41.5, 1.5, 0],
      [30.5, 42.5, 1.5, 0],
      [0, 0, 0, 0],
      [0, 0, 0, 0],
    ])
  })

  it('places a center by summing the corner and the cell size in 32 bits, rounded once', () => {
    const grid: GridSpec = {
      extent: {
        minXM: meters(-12.3),
        minYM: meters(-13.7),
        maxXM: meters(-12.1),
        maxYM: meters(-13.3),
      },
      cellSizeM: meters(0.1),
      cols: 2,
      rows: 4,
    }
    const built = texels(buildCellTextureData([{ heightM: meters(0), grid }]))
    // rounding the 64-bit sum gives the float next to each of these
    expect(built[1]?.[0]).toBe(-12.15000057220459)
    expect(built[6]?.[1]).toBe(-13.34999942779541)
  })

  it('widens a narrow cast that would need more than 2048 rows', () => {
    const built = buildCellTextureData([
      { heightM: meters(0), grid: gridAt(0, 0, 1, 1024) },
      { heightM: meters(0.5), grid: gridAt(0, 0, 1, 1024) },
      { heightM: meters(1.5), grid: gridAt(0, 0, 1, 1024) },
    ])
    expect([built.width, built.height]).toEqual([2, 1536])
    expect(texels(built)[2048]).toEqual([0.5, 0.5, 1.5, 0])
  })
})

describe('buildPanelTextureData', () => {
  // the sixth row's texel for each quad: the normal and the length of the run it starts
  const mirrorRow = (quads: readonly Occluder[]): number[][] => {
    const { width, data } = buildPanelTextureData(quads)
    return quads.map((_quad, col) => Array.from(data.subarray((5 * width + col) * 4).slice(0, 4)))
  }
  const facing = (normal: UnitVec3): Occluder => ({ ...PANELS[0]!, normal })
  const south = PANELS[0]!.normal
  const west: UnitVec3 = { x: -1, y: 0, z: 0 }
  const texel = (normal: UnitVec3, run: number): number[] => [
    ...[normal.x, normal.y, normal.z].map(Math.fround),
    run,
  ]

  it('counts the panels of one array as one run', () => {
    expect(mirrorRow(PANELS)).toEqual([4, 3, 2, 1].map((run) => texel(south, run)))
  })

  it('starts a new run where an array stands in another pose, and one where the normals differ', () => {
    const quads = [south, south, west, west, west].map(facing)
    expect(mirrorRow(quads)).toEqual([
      texel(south, 2),
      texel(south, 1),
      texel(west, 3),
      texel(west, 2),
      texel(west, 1),
    ])
    // the same to within 1e-9 is one pose, and a millionth apart is two
    const near = { ...west, z: 1e-12 }
    const apart = { ...west, z: 1e-6 }
    expect(mirrorRow([west, near, apart].map(facing)).map((row) => row[3])).toEqual([2, 1, 1])
  })

  it('gives the faces of a house nothing to mirror, and ends the run before them', () => {
    const faces = houseQuads(HOUSE)
    expect(mirrorRow([...PANELS.slice(0, 2), ...faces])).toEqual([
      texel(south, 2),
      texel(south, 1),
      ...faces.map(() => [0, 0, 0, 0]),
    ])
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

// upright panels for the closure test, which mirror the southern sun on to the ground: two facing
// south one behind the other, the front one twice in the same place as a new array starts, and one
// facing west
const uprightQuad = (normal: UnitVec3, corners: readonly (readonly number[])[]): Occluder => ({
  normal,
  corners: {
    vertices: corners.map(([xM, yM, zM]) => ({
      xM: meters(xM!),
      yM: meters(yM!),
      zM: meters(zM!),
    })),
  },
})
const facingSouth = (yM: number): Occluder =>
  uprightQuad({ x: 0, y: -1, z: 0 }, [
    [-3.1, yM, 0.4],
    [0.2, yM, 0.4],
    [0.2, yM, 2.1],
    [-3.1, yM, 2.1],
  ])
const FACING_WEST = uprightQuad({ x: -1, y: 0, z: 0 }, [
  [3.7, 1.3, 0.3],
  [3.7, -1.9, 0.3],
  [3.7, -1.9, 1.9],
  [3.7, 1.3, 1.9],
])
const CLOSURE_PANELS = [
  ...PANELS,
  // two panels in one place, with one of another pose between them in the list
  facingSouth(1.7),
  FACING_WEST,
  facingSouth(1.7),
  facingSouth(3.1),
  ...houseQuads(HOUSE),
  ...treeQuads(CROWN),
]

// skipped under bun, which has no WebGL2. `scripts/probe-bake-backends.mjs` compares the two backends
// in a browser, on whole gardens
describe.skipIf(!isWebgl2Available())('webgl2 vs cpu-reference DLI closure', () => {
  it.each([
    ['with the leaf seasons', REQUEST.leafOnMonths],
    ['with none', null],
  ] as const)(
    'agrees with the CPU oracle within tolerance on every cell, %s',
    async (_name, leafOnMonths) => {
      const request: AccumulationRequest = {
        ...REQUEST,
        leafOnMonths,
        panels: CLOSURE_PANELS,
        poseGroups: [{ ...GROUP, panels: CLOSURE_PANELS }],
        // one plane through the lower edges of the upright panels, one near their tops
        above: [0.5, 1.5].map((heightM) => ({ heightM: meters(heightM), grid: GRID })),
      }
      const cpu = createCpuReferenceBackend()
      const cpuResult = await cpu.accumulate(request, () => {})
      // the mirrored light has to be there for the two to agree about it
      const bare = CLOSURE_PANELS.map(({ normal: _normal, ...quad }) => quad)
      const bareResult = await cpu.accumulate(
        { ...request, panels: bare, poseGroups: [{ ...GROUP, panels: bare }] },
        () => {},
      )
      const total = (values: Float32Array): number => values.reduce((sum, value) => sum + value, 0)
      expect(total(cpuResult.beamWhPerM2)).toBeGreaterThan(1.001 * total(bareResult.beamWhPerM2))
      expect(total(cpuResult.diffuseWhPerM2)).toBeGreaterThan(
        1.001 * total(bareResult.diffuseWhPerM2),
      )

      const gpuBackend = createWebgl2Backend(new OffscreenCanvas(1, 1))
      expect(gpuBackend.available).toBe(true)
      const gpuResult = await gpuBackend.accumulate(request, () => {})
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

      const comparePlane = (a: PlaneAccumulation, b: PlaneAccumulation, plane: string): void => {
        compare(a.beamWhPerM2, b.beamWhPerM2, `${plane} beamWhPerM2`)
        compare(a.diffuseWhPerM2, b.diffuseWhPerM2, `${plane} diffuseWhPerM2`)
        compare(a.skyViewFactor, b.skyViewFactor, `${plane} skyViewFactor`)
        for (let m = 0; m < 12; m += 1) {
          const cpuBeam = a.monthlyBeamWhPerM2[m]
          const gpuBeam = b.monthlyBeamWhPerM2[m]
          const cpuDiffuse = a.monthlyDiffuseWhPerM2[m]
          const gpuDiffuse = b.monthlyDiffuseWhPerM2[m]
          if (cpuBeam !== undefined && gpuBeam !== undefined)
            compare(cpuBeam, gpuBeam, `${plane} monthlyBeam[${m}]`)
          if (cpuDiffuse !== undefined && gpuDiffuse !== undefined) {
            compare(cpuDiffuse, gpuDiffuse, `${plane} monthlyDiffuse[${m}]`)
          }
        }
      }

      comparePlane(cpuResult, gpuResult, 'ground')
      expect(gpuResult.above).toHaveLength(cpuResult.above.length)
      for (const [i, plane] of cpuResult.above.entries()) {
        comparePlane(plane, gpuResult.above[i]!, `plane ${i}`)
      }
    },
  )
})
