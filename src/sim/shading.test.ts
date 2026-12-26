import { describe, expect, it } from 'bun:test'
import type { GridSpec, Polygon2D, UnitVec3 } from '../types/geo'
import { arrayId } from '../types/ids'
import type {
  DerivedArrayMetrics,
  ModuleSpec,
  Occluder,
  PvArray,
  RowGeometry,
  TrackerConfig,
} from '../types/pv'
import type {
  Degrees,
  DegreesLatitude,
  EpochMillis,
  Fraction,
  KilowattsAc,
  KilowattsDc,
  Meters,
  Radians,
  WattsPeak,
} from '../types/units'
import type { SkyPatch } from '../types/weather'
import { panelSnapshot } from './geometry'
import { glassReflectance } from './glass'
import { cosDeg, degreesToRadians, sinDeg, tanDeg } from './math'
import {
  beamVisibilityRaster,
  mirroredLightRaster,
  penumbraWidthM,
  pointInPolygon,
  projectPanelToGround,
  shadedGroundFractionInfiniteRows,
} from './shading'
import { profileAngle, sunUnitVector } from './solar'
import { skyViewFactorRaster, vfGroundSky2dOracle } from './viewfactor'

/** Every array here is fixed, and a fixed pose reads no latitude, so the snapshots pass 0 */
const NO_SITE_LATITUDE_DEG = 0 as DegreesLatitude

const defaultModule: ModuleSpec = {
  widthM: 1 as Meters,
  heightM: 2 as Meters,
  nameplateWp: 400 as WattsPeak,
  bifacialityFactor: 0.7 as Fraction,
  transmittanceFraction: 0 as Fraction,
  rearReflectance: 0.05 as Fraction,
  backsheet: 'glass-glass',
}

const defaultDerived: DerivedArrayMetrics = {
  groundCoverRatio: 0 as Fraction,
  projectedGroundCoverRatio: 0 as Fraction,
  maxHeightM: 0 as Meters,
  nameplateDcKw: 0 as KilowattsDc,
  nameplateAcKw: 0 as KilowattsAc,
}

const makeArray = (geometry: Partial<RowGeometry>, tracker: TrackerConfig): PvArray => ({
  id: arrayId('test-array'),
  label: 'test',
  geometry: {
    collectorWidthM: 2 as Meters,
    pitchM: 5 as Meters,
    rowLengthM: 10 as Meters,
    rowCount: 3,
    modulesPerRow: 2,
    clearanceHeightM: 3 as Meters,
    rowAzimuthDeg: 180 as Degrees,
    originM: { xM: 0 as Meters, yM: 0 as Meters },
    ...geometry,
  },
  tracker,
  module: defaultModule,
  derived: defaultDerived,
})

describe('pointInPolygon', () => {
  const square: Polygon2D = {
    exterior: [
      { xM: 0 as Meters, yM: 0 as Meters },
      { xM: 10 as Meters, yM: 0 as Meters },
      { xM: 10 as Meters, yM: 10 as Meters },
      { xM: 0 as Meters, yM: 10 as Meters },
    ],
    holes: [
      [
        { xM: 4 as Meters, yM: 4 as Meters },
        { xM: 6 as Meters, yM: 4 as Meters },
        { xM: 6 as Meters, yM: 6 as Meters },
        { xM: 4 as Meters, yM: 6 as Meters },
      ],
    ],
  }

  it('is true inside the exterior and outside every hole', () => {
    expect(pointInPolygon({ xM: 1 as Meters, yM: 1 as Meters }, square)).toBe(true)
  })

  it('is false inside a hole', () => {
    expect(pointInPolygon({ xM: 5 as Meters, yM: 5 as Meters }, square)).toBe(false)
  })

  it('is false outside the exterior', () => {
    expect(pointInPolygon({ xM: 20 as Meters, yM: 20 as Meters }, square)).toBe(false)
  })
})

describe('projectPanelToGround', () => {
  const array = makeArray(
    {},
    { mode: 'fixed', tiltDeg: 20 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
  )
  const panel = panelSnapshot(
    [array],
    0 as EpochMillis,
    45 as Degrees,
    180 as Degrees,
    NO_SITE_LATITUDE_DEG,
  ).panels[0]

  it('returns an empty exterior when the sun is at or below the horizon', () => {
    if (!panel) throw new Error('fixture panel missing')
    const sun = sunUnitVector(-5 as Degrees, 180 as Degrees)
    expect(projectPanelToGround(panel, sun).exterior).toHaveLength(0)
  })
})

describe('penumbraWidthM', () => {
  it('is 0.0093 rad times slant distance', () => {
    expect(penumbraWidthM(8 as Meters)).toBeCloseTo(0.0744, 10)
  })
})

describe('beamVisibilityRaster', () => {
  it('stays within [transmittance, 1]', () => {
    const array = makeArray(
      {},
      { mode: 'fixed', tiltDeg: 20 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
    )
    const { panels } = panelSnapshot(
      [array],
      0 as EpochMillis,
      45 as Degrees,
      180 as Degrees,
      NO_SITE_LATITUDE_DEG,
    )
    const grid: GridSpec = {
      extent: { minXM: -5 as Meters, minYM: -5 as Meters, maxXM: 5 as Meters, maxYM: 5 as Meters },
      cellSizeM: 0.5 as Meters,
      cols: 20,
      rows: 20,
    }
    const sun = sunUnitVector(30 as Degrees, 180 as Degrees)
    const transmittance = 0.3 as Fraction
    const visibility = beamVisibilityRaster(grid, panels, sun, transmittance, 2)
    for (let i = 0; i < visibility.length; i += 1) {
      const v = visibility[i] ?? -1
      expect(v).toBeGreaterThanOrEqual(transmittance)
      expect(v).toBeLessThanOrEqual(1)
    }
  })
})

// pvlib.bifacial.utils.vf_ground_sky_2d golden values, matched to within 0.002 absolute
describe('vfGroundSky2dOracle', () => {
  it('matches pvlib for a tilted, high-clearance row', () => {
    const clearanceHeightM = 2.5 - Math.sin((20 * Math.PI) / 180)
    const result = vfGroundSky2dOracle(
      2 as Meters,
      5 as Meters,
      20 as Degrees,
      clearanceHeightM as Meters,
      10,
    )
    const expected = [
      0.5418857521, 0.551067175, 0.5822070508, 0.6221428751, 0.6569602773, 0.67581099, 0.6722999572,
      0.6441667026, 0.600728007, 0.5607097421,
    ]
    for (const [i, e] of expected.entries())
      expect(Math.abs((result[i] ?? 0) - e)).toBeLessThan(0.002)
  })

  it('matches pvlib for a flat, low-clearance row', () => {
    const result = vfGroundSky2dOracle(2 as Meters, 4 as Meters, 0 as Degrees, 2 as Meters, 10)
    const expected = [
      0.4316186572, 0.4444828928, 0.4783614283, 0.5203908174, 0.5542686073, 0.5671313501,
      0.5542648717, 0.5203833387, 0.4783501916, 0.4444678757,
    ]
    for (const [i, e] of expected.entries())
      expect(Math.abs((result[i] ?? 0) - e)).toBeLessThan(0.002)
  })
})

// Shared many-row, long-row fixture: interior cells here approach the infinite-row limit
// that the analytic oracle assumes, so its own edges and array ends must stay far away
const MANY_ROWS = {
  collectorWidthM: 2 as Meters,
  pitchM: 5 as Meters,
  tiltDeg: 20 as Degrees,
  clearanceHeightM: (2.5 - Math.sin((20 * Math.PI) / 180)) as Meters,
  rowLengthM: 500 as Meters,
  rowCount: 25,
}

const manyRowArray = makeArray(
  {
    collectorWidthM: MANY_ROWS.collectorWidthM,
    pitchM: MANY_ROWS.pitchM,
    clearanceHeightM: MANY_ROWS.clearanceHeightM,
    rowLengthM: MANY_ROWS.rowLengthM,
    rowCount: MANY_ROWS.rowCount,
    modulesPerRow: 1,
    // rows running east-west, facing south: `rowAzimuthDeg` is the direction the rows RUN, so it
    // has to be perpendicular to the way the modules face. Setting it to the surface azimuth would
    // only look coherent if `panelSnapshot` also had its two horizontal axes exchanged: two
    // matching errors read as one correct array. The comparisons below can't catch that kind of
    // double error
    rowAzimuthDeg: 90 as Degrees,
    originM: { xM: 0 as Meters, yM: 0 as Meters },
  },
  { mode: 'fixed', tiltDeg: MANY_ROWS.tiltDeg, surfaceAzimuthDeg: 180 as Degrees },
)

const manyRowPanels = panelSnapshot(
  [manyRowArray],
  0 as EpochMillis,
  45 as Degrees,
  180 as Degrees,
  NO_SITE_LATITUDE_DEG,
).panels

// A locally-built dense Reinhart-class hemisphere, built here without importing src/sim/skydome.ts.
// solidAngle = (sin a2 - sin a1) * dAzimuthRad
const buildHemispherePatches = (altBands: number, azBins: number): SkyPatch[] => {
  const patches: SkyPatch[] = []
  const dAzRad = (2 * Math.PI) / azBins
  for (let i = 0; i < altBands; i += 1) {
    const alt1 = (i * 90) / altBands
    const alt2 = ((i + 1) * 90) / altBands
    const solidAngleSr =
      (Math.sin(degreesToRadians(alt2)) - Math.sin(degreesToRadians(alt1))) * dAzRad
    for (let j = 0; j < azBins; j += 1) {
      patches.push({
        index: i * azBins + j,
        altitudeDeg: ((alt1 + alt2) / 2) as Degrees,
        azimuthDeg: (((j + 0.5) * 360) / azBins) as Degrees,
        solidAngleSr,
        cumulativeRadianceWhPerM2: 0,
      })
    }
  }
  return patches
}

describe('skyViewFactorRaster vs vfGroundSky2dOracle (polygon-projection closure)', () => {
  it('agrees with the infinite-row oracle across a cross-row strip through the array center', () => {
    const samples = 24
    const cellSizeM = MANY_ROWS.pitchM / samples
    const periods = 3
    const halfRows = (periods * samples) / 2
    const grid: GridSpec = {
      extent: {
        minXM: (-cellSizeM / 2) as Meters,
        maxXM: (cellSizeM / 2) as Meters,
        minYM: (-(halfRows + 0.5) * cellSizeM) as Meters,
        maxYM: ((periods * samples - halfRows + 0.5) * cellSizeM) as Meters,
      },
      cellSizeM: cellSizeM as Meters,
      cols: 1,
      rows: periods * samples,
    }
    const patches = buildHemispherePatches(60, 90)
    const measured = skyViewFactorRaster(grid, manyRowPanels, patches)
    const oracle = vfGroundSky2dOracle(
      MANY_ROWS.collectorWidthM,
      MANY_ROWS.pitchM,
      MANY_ROWS.tiltDeg,
      MANY_ROWS.clearanceHeightM,
      samples,
    )

    // grid cell centers sit at exact multiples of cellSizeM, so only an integer index shift
    // and a possible mirror remain unknown between the raster's y axis and the oracle's u axis
    let worstCase = Infinity
    for (const dir of [1, -1]) {
      for (let shift = 0; shift < samples; shift += 1) {
        let maxErr = 0
        for (let r = 0; r < grid.rows; r += 1) {
          const idx = (((dir * (r - halfRows) + shift) % samples) + samples) % samples
          const err = Math.abs((measured[r] ?? 0) - (oracle[idx] ?? 0))
          if (err > maxErr) maxErr = err
        }
        if (maxErr < worstCase) worstCase = maxErr
      }
    }
    // measured worst-case absolute agreement with a locally-built 60x90-patch hemisphere: 0.0043
    expect(worstCase).toBeLessThan(0.01)
  }, 30_000)
})

describe('pitch-averaged shaded ground fraction vs shadedGroundFractionInfiniteRows', () => {
  // the SURFACE azimuth, which is what decides a profile angle and what `pv/chain.ts` passes.
  // It's the row azimuth turned ninety degrees, and the two are easy to swap by accident
  const surfaceAzimuthRad = degreesToRadians(180) as Radians

  it.each([
    { elevationDeg: 40, azimuthDeg: 180 },
    { elevationDeg: 25, azimuthDeg: 150 },
  ])('matches at elevation $elevationDeg, azimuth $azimuthDeg', ({ elevationDeg, azimuthDeg }) => {
    const sun = sunUnitVector(elevationDeg as Degrees, azimuthDeg as Degrees)
    const { psiRad, side } = profileAngle(
      degreesToRadians(elevationDeg) as Radians,
      degreesToRadians(azimuthDeg) as Radians,
      surfaceAzimuthRad,
    )
    const expected = shadedGroundFractionInfiniteRows(
      MANY_ROWS.collectorWidthM,
      MANY_ROWS.pitchM,
      MANY_ROWS.tiltDeg,
      psiRad,
      side,
    )

    const samples = 40
    const cellSizeM = MANY_ROWS.pitchM / samples
    const halfSpanM = (samples / 2) * cellSizeM
    const grid: GridSpec = {
      extent: {
        minXM: (-cellSizeM / 2) as Meters,
        maxXM: (cellSizeM / 2) as Meters,
        minYM: -halfSpanM as Meters,
        maxYM: halfSpanM as Meters,
      },
      cellSizeM: cellSizeM as Meters,
      cols: 1,
      rows: samples,
    }
    const visibility = beamVisibilityRaster(grid, manyRowPanels, sun, 0 as Fraction, 4)
    let sum = 0
    for (let i = 0; i < visibility.length; i += 1) sum += 1 - (visibility[i] ?? 0)
    const measured = sum / visibility.length

    // measured absolute error: 0.0014 at elevation 40 deg, 0.0013 at elevation 25 deg
    expect(Math.abs(measured - expected)).toBeLessThan(0.005)
  })
})

// a quad from corners given as (x, y, z), with a panel's normal where one is given
const quadOf = (
  corners: readonly (readonly [number, number, number])[],
  extra: Partial<Occluder> = {},
): Occluder => ({
  corners: {
    vertices: corners.map(([xM, yM, zM]) => ({
      xM: xM as Meters,
      yM: yM as Meters,
      zM: zM as Meters,
    })),
  },
  ...extra,
})

// a level quad `zM` up, from `fromXM` to `toXM` and well past the panels across
const roof = (zM: number, fromXM: number, toXM: number, extra: Partial<Occluder> = {}) =>
  quadOf(
    [
      [fromXM, -2, zM],
      [toXM, -2, zM],
      [toXM, 2, zM],
      [fromXM, 2, zM],
    ],
    extra,
  )

// an upright panel 2 m wide and 2 m tall from 1 m up, facing east, `atXM` east of the origin
const upright = (atXM: number): Occluder =>
  quadOf(
    [
      [atXM, -1, 1],
      [atXM, 1, 1],
      [atXM, 1, 3],
      [atXM, -1, 3],
    ],
    { normal: { x: 1, y: 0, z: 0 } },
  )

// a panel 2 m wide and 2 m up its slope from 1 m up, rising north at 30 degrees
const TILTED = quadOf(
  [
    [-1, 0, 1],
    [1, 0, 1],
    [1, 2 * cosDeg(30), 1 + 2 * sinDeg(30)],
    [-1, 2 * cosDeg(30), 1 + 2 * sinDeg(30)],
  ],
  { normal: { x: 0, y: -sinDeg(30), z: cosDeg(30) } },
)

describe('mirroredLightRaster', () => {
  const cell = 0.05
  const grid: GridSpec = {
    extent: {
      minXM: -10 as Meters,
      minYM: -2 as Meters,
      maxXM: 10 as Meters,
      maxYM: 2 as Meters,
    },
    cellSizeM: cell as Meters,
    cols: 400,
    rows: 80,
  }
  const cells = Array.from({ length: grid.cols * grid.rows }, (_v, i) => ({
    xM: grid.extent.minXM + ((i % grid.cols) + 0.5) * cell,
    yM: grid.extent.minYM + (Math.floor(i / grid.cols) + 0.5) * cell,
  }))
  const eastSun = sunUnitVector(20 as Degrees, 90 as Degrees)
  // the low east sun in an upright panel lands east of it, between where its foot and its head send it
  const uprightPatch = { x: [1 / tanDeg(20), 3 / tanDeg(20)], y: [-1, 1] } as const

  const inside = (
    point: { readonly xM: number; readonly yM: number },
    patch: { readonly x: readonly [number, number]; readonly y: readonly [number, number] },
  ): boolean =>
    point.xM > patch.x[0] && point.xM < patch.x[1] && point.yM > patch.y[0] && point.yM < patch.y[1]
  const largest = (values: Float32Array): number => values.reduce((a, b) => Math.max(a, b), 0)
  // the most any cell of `values` differs from the figure wanted of it
  const worst = (values: Float32Array, wanted: (cell: number) => number): number =>
    values.reduce((off, value, i) => Math.max(off, Math.abs(value - wanted(i))), 0)

  it.each([
    {
      // the angle of incidence is 20 degrees, and a vertical mirror keeps the ray's height, so q.z
      // is s.z
      name: 'an upright panel and a low sun before it',
      panel: upright(0),
      sun: eastSun,
      patch: uprightPatch,
      cosIncidence: cosDeg(20),
      steeper: 1,
      panelAreaM2: 4,
    },
    {
      // the low sun is behind the panel, so its back face mirrors it down at 40 degrees from the
      // zenith, from a sun 10 degrees up, at 70 degrees incidence
      name: 'a tilted panel and a low sun behind it, on its back face',
      panel: TILTED,
      sun: sunUnitVector(10 as Degrees, 0 as Degrees),
      patch: {
        x: [-1, 1] as const,
        y: [-tanDeg(40), 2 * cosDeg(30) - 2 * tanDeg(40)] as const,
      },
      cosIncidence: cosDeg(70),
      steeper: cosDeg(40) / sinDeg(10),
      panelAreaM2: 4,
    },
  ])(
    'puts $name where the geometry does',
    ({ panel, sun, patch, cosIncidence, steeper, panelAreaM2 }) => {
      const light = mirroredLightRaster(grid, [panel], sun)
      const lit = glassReflectance(cosIncidence) * steeper
      expect(worst(light, (i) => (inside(cells[i]!, patch) ? lit : 0))).toBeLessThan(1e-6)
      // summed over the ground it's R |s.n| times the panel's area times the light square on to the sun,
      // which is 1 / s.z of the light on open level ground
      const total = light.reduce((sum, value) => sum + value, 0) * cell * cell
      const wanted = (glassReflectance(cosIncidence) * cosIncidence * panelAreaM2) / sun.z
      const span = Math.min(patch.x[1] - patch.x[0], patch.y[1] - patch.y[0])
      expect(Math.abs(total / wanted - 1)).toBeLessThan(cell / span)
    },
  )

  it('mirrors nothing off a quad with no normal', () => {
    const { normal: _normal, ...plain } = upright(0)
    expect(largest(mirroredLightRaster(grid, [plain], eastSun))).toBe(0)
  })

  it('shows a point the nearer of two mirrors alone, and two in one place as one', () => {
    const once = glassReflectance(cosDeg(20))
    // the second panel stands 3 m behind the first, where its own reflection would fall on top of
    // the first's
    for (const panels of [
      [upright(0), upright(-3)],
      [upright(0), upright(0)],
    ]) {
      const light = mirroredLightRaster(grid, panels, eastSun)
      // the figure of one mirror in every cell of the first's patch, and no more anywhere
      expect(
        worst(light, (i) => (inside(cells[i]!, uprightPatch) ? once : light[i]!)),
      ).toBeLessThan(1e-6)
      expect(largest(light)).toBeCloseTo(once, 6)
    }
  })

  // the way to the mirror stays under 3 m and the way on to the sun climbs through 5 m beyond
  // x = 5.5, so each roof below stands in one leg alone
  const firstLeg = (extra?: Partial<Occluder>) => roof(0.5, 0.1, 10, extra)
  const secondLeg = (extra?: Partial<Occluder>) => roof(5, 0.5, 12, extra)

  it('takes it out where a second panel stands in either leg', () => {
    const level = { normal: { x: 0, y: 0, z: 1 } }
    for (const panel of [firstLeg(level), secondLeg(level)]) {
      expect(largest(mirroredLightRaster(grid, [upright(0), panel], eastSun))).toBe(0)
    }
  })

  it("leaves a crown's transmittance of it, the lesser of the two legs' where both cross one", () => {
    const whole = mirroredLightRaster(grid, [upright(0)], eastSun)
    const thin = { transmittance: 0.2 as Fraction }
    const thick = { transmittance: 0.6 as Fraction }
    for (const crowns of [
      [firstLeg(thin)],
      [secondLeg(thin)],
      [firstLeg(thin), secondLeg(thick)],
      [firstLeg(thick), secondLeg(thin)],
    ]) {
      const left = mirroredLightRaster(grid, [upright(0), ...crowns], eastSun)
      expect(worst(left, (i) => 0.2 * whole[i]!)).toBeLessThan(1e-6)
    }
  })
})

// the quads as a plane `byM` up reads them: every corner that much lower
const lowered = (quads: readonly Occluder[], byM: number): Occluder[] =>
  quads.map((quad) => ({
    ...quad,
    corners: {
      vertices: quad.corners.vertices.map((v) => ({ ...v, zM: (v.zM - byM) as Meters })),
    },
  }))

describe('a quad partly under the plane the shadows fall on', () => {
  const grid: GridSpec = {
    extent: { minXM: -6 as Meters, minYM: -6 as Meters, maxXM: 6 as Meters, maxYM: 6 as Meters },
    cellSizeM: 0.25 as Meters,
    cols: 48,
    rows: 48,
  }
  const suns = [
    [20, 137],
    [33, 190],
    [62, 225],
    [60, 20],
  ].map(([elevation, azimuth]) => sunUnitVector(elevation as Degrees, azimuth as Degrees))
  const cast = (quads: readonly Occluder[], sun: UnitVec3) =>
    beamVisibilityRaster(grid, quads, sun, 0 as Fraction, 1)

  it('casts what a wall half as tall casts, once it is lowered by half', () => {
    const wall = (heightM: number) =>
      quadOf([
        [-2, 0.13, 0],
        [2, 0.13, 0],
        [2, 0.13, heightM],
        [-2, 0.13, heightM],
      ])
    for (const sun of suns) {
      const half = cast([wall(1.5)], sun)
      expect(half.some((visible) => visible < 1)).toBe(true)
      expect(cast(lowered([wall(3)], 1.5), sun)).toEqual(half)
    }
  })

  it('shades a cell where a ray from it meets the part above, and nowhere else', () => {
    // in the plane z = y, so its south half lies under the ground
    const sloped = quadOf([
      [-2, -1, -1],
      [2, -1, -1],
      [2, 1, 1],
      [-2, 1, 1],
    ])
    for (const sun of suns) {
      const visibility = cast([sloped], sun)
      const wanted = Float32Array.from(visibility, (_visible, cell) => {
        const x = -6 + ((cell % 48) + 0.5) * 0.25
        const y = -6 + (Math.floor(cell / 48) + 0.5) * 0.25
        // how far along the ray from the cell the quad's plane stands
        const t = y / (sun.z - sun.y)
        return t > 0 && Math.abs(x + sun.x * t) < 2 && Math.abs(y + sun.y * t) < 1 ? 0 : 1
      })
      expect(wanted.some((visible) => visible === 0)).toBe(true)
      expect(visibility).toEqual(wanted)
    }
  })

  it('casts nothing where all of it lies under', () => {
    const [sunk] = lowered([TILTED], 4)
    for (const sun of suns) {
      expect(projectPanelToGround(sunk as Occluder, sun).exterior).toHaveLength(0)
      expect(cast([sunk as Occluder], sun).every((visible) => visible === 1)).toBe(true)
    }
  })
})
