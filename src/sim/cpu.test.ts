import { describe, expect, it } from 'bun:test'
import type { GridSpec, Vec3M } from '../types/geo'
import type { Obstruction } from '../types/garden'
import { obstructionId } from '../types/ids'
import type { Occluder } from '../types/pv'
import { degrees, fraction, meters } from '../types/units'
import type { CumulativeSky } from '../types/weather'
import type { AccumulationRequest, AccumulationResult, CastPlane } from './backend'
import { createCpuReferenceBackend } from './cpu'
import { treeQuads } from './obstruction'
import { patchWeightsOfSkies } from './skydome'
import { sunUnitVector } from './solar'

const GRID: GridSpec = {
  extent: { minXM: meters(-8), minYM: meters(-4), maxXM: meters(8), maxYM: meters(4) },
  cellSizeM: meters(0.25),
  cols: 64,
  rows: 32,
}

const corner = (xM: number, yM: number, zM: number): Vec3M => ({
  xM: meters(xM),
  yM: meters(yM),
  zM: meters(zM),
})

// an upright panel across the origin facing east, 4 m wide and 2 m tall from 1 m up
const PANEL: Occluder = {
  normal: { x: 1, y: 0, z: 0 },
  corners: {
    vertices: [corner(0, -2, 1), corner(0, 2, 1), corner(0, 2, 3), corner(0, -2, 3)],
  },
}

// a crown in the way of part of the panel's mirrored light, thinner when leafless
const CROWN: Obstruction = {
  id: obstructionId('tree-1'),
  kind: 'tree',
  label: 'crown',
  footprint: {
    exterior: [
      { xM: meters(3), yM: meters(-1) },
      { xM: meters(4), yM: meters(-1) },
      { xM: meters(4), yM: meters(1) },
      { xM: meters(3), yM: meters(1) },
    ],
    holes: [],
  },
  crownBaseM: meters(1),
  heightM: meters(2),
  evergreen: false,
  transmittance: fraction(0.2),
  leaflessTransmittance: fraction(0.6),
}

// suns and sky patches on both sides of the panel, low enough to show in it
const skyOf = (scale: number): CumulativeSky => ({
  subdivision: 'tregenza-mf1',
  patches: [20, 40, 60].flatMap((altitude, ring) =>
    [90, 180, 270].map((azimuth, i) => ({
      index: ring * 3 + i,
      altitudeDeg: degrees(altitude),
      azimuthDeg: degrees(azimuth),
      solidAngleSr: 0.35,
      cumulativeRadianceWhPerM2: scale * (40 + 10 * ring + i),
    })),
  ),
  sunDirections: [
    [15, 90],
    [30, 100],
    [50, 180],
    [25, 260],
  ].map(([altitude, azimuth]) => ({
    ...sunUnitVector(degrees(altitude!), degrees(azimuth!)),
    beamWeightWhPerM2: scale * 200,
  })),
  substepsPerHour: 4,
  binningDeg: degrees(2),
})

const SKY = skyOf(1)
const MONTHS = Array.from({ length: 12 }, (_unused, month) => skyOf(0.5 + month / 24))
const WINDOW = skyOf(0.25)

const requestOf = (
  quads: readonly Occluder[],
  leafOnMonths: AccumulationRequest['leafOnMonths'],
): AccumulationRequest => ({
  grid: GRID,
  panels: quads,
  sky: SKY,
  monthlySkies: MONTHS,
  windowSkies: [WINDOW],
  leafOnMonths,
  beamPanels: null,
  poseGroups: [
    {
      panels: quads,
      weights: patchWeightsOfSkies(SKY, MONTHS, [WINDOW]),
      carriesSkyViewFactor: true,
    },
  ],
  passesPerFrame: 40,
  frameBudgetMs: 8,
})

const accumulate = (request: AccumulationRequest): Promise<AccumulationResult> =>
  createCpuReferenceBackend().accumulate(request, () => {})

const bake = (
  quads: readonly Occluder[],
  leafOnMonths: AccumulationRequest['leafOnMonths'],
): Promise<AccumulationResult> => accumulate(requestOf(quads, leafOnMonths))

// each sum of light the bake keeps with the mirrored light in it
const sums = (result: AccumulationResult): readonly (readonly [string, Float32Array])[] => [
  ['beam', result.beamWhPerM2],
  ['diffuse', result.diffuseWhPerM2],
  ...result.monthlyBeamWhPerM2.map((values, m) => [`beam of month ${m}`, values] as const),
  ...result.monthlyDiffuseWhPerM2.map((values, m) => [`diffuse of month ${m}`, values] as const),
]

const totalOf = (values: Float32Array): number => values.reduce((sum, value) => sum + value, 0)

describe('the CPU reference backend and the light the panels mirror down', () => {
  const quads = [PANEL, ...treeQuads(CROWN)]
  const plain = quads.map(({ normal: _normal, ...quad }) => quad)

  it.each([
    ['with no leaf seasons', null],
    ['with a leafless half of the year', MONTHS.map((_sky, month) => month % 2 === 0)],
  ] as const)(
    'adds it to the months and the year, and leaves the time window and the sky view factor, %s',
    async (_name, leafOnMonths) => {
      const mirrored = await bake(quads, leafOnMonths)
      const without = await bake(plain, leafOnMonths)
      const before = sums(without)
      for (const [i, [name, values]] of sums(mirrored).entries()) {
        const bare = before[i]![1]
        expect(
          values.every((value, cell) => value >= bare[cell]!),
          `${name}, a cell that lost light`,
        ).toBe(true)
        expect(totalOf(values), name).toBeGreaterThan(totalOf(bare))
      }
      expect(mirrored.windowWhPerM2).toEqual(without.windowWhPerM2)
      expect(mirrored.skyViewFactor).toEqual(without.skyViewFactor)
    },
  )
})

describe('the CPU reference backend and the planes above the ground', () => {
  // the quads of a panel and a crown, `eastM` further east and `downM` lower
  const moved = (eastM: number, downM: number): readonly Occluder[] =>
    [PANEL, ...treeQuads(CROWN)].map((quad) => ({
      ...quad,
      corners: {
        vertices: quad.corners.vertices.map(({ xM, yM, zM }) => corner(xM + eastM, yM, zM - downM)),
      },
    }))
  // the request's own quads, each sun's and the sky's are three different sets, as a tracker's
  // are, and all of them `downM` lower
  const posed = (
    downM: number,
    leafOnMonths: AccumulationRequest['leafOnMonths'],
  ): AccumulationRequest => ({
    ...requestOf(moved(0, downM), leafOnMonths),
    beamPanels: (index) => moved(0.2 * index, downM),
    poseGroups: [
      {
        panels: moved(-0.5, downM),
        weights: patchWeightsOfSkies(SKY, MONTHS, [WINDOW]),
        carriesSkyViewFactor: true,
      },
    ],
  })
  // a plane over the whole grid, and a smaller one over its middle
  const above: readonly CastPlane[] = [
    { heightM: meters(0.5), grid: GRID },
    {
      heightM: meters(1.5),
      grid: {
        extent: { minXM: meters(-2), minYM: meters(-1), maxXM: meters(2), maxYM: meters(1) },
        cellSizeM: meters(0.25),
        cols: 16,
        rows: 8,
      },
    },
  ]
  const figures = ({
    above: _above,
    backend: _backend,
    elapsedMs: _ms,
    ...rest
  }: AccumulationResult) => rest

  it.each([
    ['with no leaf seasons', null],
    ['with a leafless half of the year', MONTHS.map((_sky, month) => month % 2 === 0)],
  ] as const)(
    'reads each as the ground with every quad that much lower, the time window on the ground alone, %s',
    async (_name, leafOnMonths) => {
      const together = await accumulate({ ...posed(0, leafOnMonths), above })
      for (const [i, { heightM, grid }] of above.entries()) {
        const lowered = await accumulate({ ...posed(heightM, leafOnMonths), grid })
        expect(together.above[i]).toEqual({ ...figures(lowered), windowWhPerM2: [] })
      }
      const alone = await accumulate(posed(0, leafOnMonths))
      expect(alone.above).toEqual([])
      expect(figures(together)).toEqual(figures(alone))
      expect(together.windowWhPerM2).toHaveLength(1)
    },
  )
})
