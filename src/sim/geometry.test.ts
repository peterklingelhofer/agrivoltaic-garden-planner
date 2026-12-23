import { describe, expect, it } from 'bun:test'
import type { Extent2D } from '../types/geo'
import { arrayId } from '../types/ids'
import {
  type DerivedArrayMetrics,
  isSingleAxisTracker,
  type ModuleSpec,
  type PvArray,
  type RowGeometry,
  type TrackerConfig,
} from '../types/pv'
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
  Millibars,
  Radians,
  WattsPeak,
} from '../types/units'
import {
  backtrackRotationDeg,
  derivedArrayMetrics,
  edgeHeightsAboutAxisM,
  edgeHeightsM,
  edgeReachM,
  gridForExtent,
  groundCoverRatio,
  minClearanceHeightM,
  minimumPitchM,
  moduleStackCount,
  PANELS_ABOVE_AXIS_ONE_HIGH_M,
  PANELS_ABOVE_AXIS_STACKED_M,
  panelSnapshot,
  panelsAboveAxisM,
  projectedGroundCoverRatio,
  sceneExtent,
  slopedAxisOf,
  solarTimeHours,
  surfaceOrientation,
  trackerRotationDeg,
} from './geometry'
import { cosDeg, sinDeg } from './math'
import { spaPosition } from './solar'

const DEG_TO_RAD = Math.PI / 180

/** Every pose but the crop-favoring one reads no latitude, so the tests of the others pass 0 */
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

const rawArray = (
  geometry: Partial<RowGeometry>,
  tracker: TrackerConfig,
  module: ModuleSpec = defaultModule,
): PvArray => ({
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
  module,
  derived: defaultDerived,
})

/**
 * Most of these tests pose a tracker about its axis, so a single-axis tracker that stores no height
 * for its module plane above the axis is given 0 here, where the app would give it the default for
 * its module stack. The tests of that height itself build their arrays with `rawArray` or say what
 * they store
 */
const makeArray = (geometry: Partial<RowGeometry>, tracker: TrackerConfig): PvArray => {
  const array = rawArray(geometry, tracker)
  return isSingleAxisTracker(tracker) && tracker.panelsAboveAxisM === undefined
    ? { ...array, tracker: { ...tracker, panelsAboveAxisM: 0 as Meters } }
    : array
}

describe('groundCoverRatio / projectedGroundCoverRatio', () => {
  it('is W/P, unaffected by tilt', () => {
    expect(groundCoverRatio(4 as Meters, 8 as Meters)).toBeCloseTo(0.5, 12)
  })

  it('projected GCR shrinks with tilt and matches GCR at tilt 0', () => {
    expect(projectedGroundCoverRatio(4 as Meters, 8 as Meters, 0 as Degrees)).toBeCloseTo(0.5, 12)
    expect(projectedGroundCoverRatio(4 as Meters, 8 as Meters, 60 as Degrees)).toBeCloseTo(0.25, 6)
  })
})

describe('backtrackRotationDeg', () => {
  it('reduces |rotation| when rows would self-shade', () => {
    const psi = (30 * DEG_TO_RAD) as Radians
    const rotation = backtrackRotationDeg(45 as Degrees, 3 as Meters, 2 as Meters, psi)
    expect(Math.abs(rotation)).toBeLessThan(45)
  })

  it('leaves rotation untouched when the pitch already prevents self-shading', () => {
    const psi = (30 * DEG_TO_RAD) as Radians
    const rotation = backtrackRotationDeg(45 as Degrees, 10 as Meters, 2 as Meters, psi)
    expect(rotation).toBeCloseTo(45, 12)
  })
})

describe('minimumPitchM', () => {
  it('reproduces the worked case P = W(cos b + sin b / tan psi_min)', () => {
    const tiltDeg = 30
    const minPsiRad = 20 * DEG_TO_RAD
    const expected =
      2 * (Math.cos(tiltDeg * DEG_TO_RAD) + Math.sin(tiltDeg * DEG_TO_RAD) / Math.tan(minPsiRad))
    expect(minimumPitchM(2 as Meters, tiltDeg as Degrees, minPsiRad as Radians)).toBeCloseTo(
      expected,
      9,
    )
  })
})

/**
 * pvlib 0.16.1's `tracking.singleaxis` with `backtrack=True`, its `tracker_theta` at ten suns
 * (apparent zenith, azimuth) across a summer day. The same rows pin the Rust copy in
 * `crates/agv-sim/tests/pvlib_tracking.rs`. The last sun sits behind the tilted axis, where the
 * ideal rotation passes 90 degrees, and the last two rows turn the axis off south
 */
const PVLIB_SUNS = [
  [88, 62],
  [80, 75],
  [70, 88],
  [55, 100],
  [35, 125],
  [20, 180],
  [45, 245],
  [72, 275],
  [86, 296],
  [84, 330],
] as const

const PVLIB_BACKTRACKING = [
  {
    axisTiltDeg: 0,
    axisAzimuthDeg: 180,
    maxRotationDeg: 60,
    gcr: 0.5,
    thetas: [
      -2.268428912, -10.703290937, -23.177877285, -54.586816547, -29.837566478, 0, 42.186261181,
      20.264118424, 4.475796987, 12.423179667,
    ],
  },
  {
    axisTiltDeg: 0,
    axisAzimuthDeg: 180,
    maxRotationDeg: 90,
    gcr: 0.25,
    thetas: [
      -6.830432442, -35.570527903, -69.988776342, -54.586816547, -29.837566478, 0, 42.186261181,
      71.935701973, 13.626524728, 43.499947639,
    ],
  },
  {
    axisTiltDeg: 0,
    axisAzimuthDeg: 0,
    maxRotationDeg: 55,
    gcr: 0.4,
    thetas: [
      3.405095523, 16.330992865, 38.804958386, 54.586816547, 29.837566478, 0, -42.186261181,
      -32.759797448, -6.732702229, -19.078227109,
    ],
  },
  {
    axisTiltDeg: 20,
    axisAzimuthDeg: 180,
    maxRotationDeg: 60,
    gcr: 0.4,
    thetas: [
      -29.210287896, -6.91649598, -33.355631134, -53.928996393, -28.037137931, 0, 39.892077369,
      26.330317085, 18.841337483, 60,
    ],
  },
  {
    axisTiltDeg: 10,
    axisAzimuthDeg: 90,
    maxRotationDeg: 55,
    gcr: 0.35,
    thetas: [
      -55, -37.167822302, -3.753376152, 11.407986337, 20.322665563, 20.283559455, 27.05616033,
      -30.66421778, -45.132866523, -2.050991285,
    ],
  },
  {
    axisTiltDeg: 30,
    axisAzimuthDeg: 225,
    maxRotationDeg: 70,
    gcr: 0.3,
    thetas: [
      -70, -70, -18.473316972, -68.685717289, -40.575534217, -14.506303616, 14.360825242,
      51.801617572, 36.731076575, 9.882031247,
    ],
  },
] as const
describe('trackerRotationDeg against pvlib', () => {
  it('backtracks where pvlib does, and stops where it does', () => {
    for (const row of PVLIB_BACKTRACKING) {
      const array = makeArray(
        { collectorWidthM: 2 as Meters, pitchM: (2 / row.gcr) as Meters },
        {
          mode: row.axisTiltDeg === 0 ? 'single-axis-horizontal-ns' : 'single-axis-tilted',
          axisTiltDeg: row.axisTiltDeg as Degrees,
          axisAzimuthDeg: row.axisAzimuthDeg as Degrees,
          maxRotationDeg: row.maxRotationDeg as Degrees,
          backtracking: true,
        },
      )
      PVLIB_SUNS.forEach(([zenith, azimuth], index) => {
        const rotation = trackerRotationDeg(
          array,
          (90 - zenith) as Degrees,
          azimuth as Degrees,
          NO_SITE_LATITUDE_DEG,
        )
        expect(rotation).toBeCloseTo(row.thetas[index] ?? Number.NaN, 6)
      })
    }
  })
})

/**
 * pvlib 0.16.1's `surface_tilt` and `surface_azimuth` for each row of `PVLIB_BACKTRACKING`, in its
 * order, at the same ten suns, from `calc_surface_orientation`. Where the tilt is 0 a level tracker
 * has no facing, and pvlib sets the azimuth a quarter turn from the axis on the side the planner
 * doesn't, so the azimuth is compared where the panel is tilted. The same rows pin the Rust copy in
 * `crates/agv-sim/tests/pvlib_tracking.rs`
 */
const PVLIB_SURFACES = [
  {
    tilts: [
      2.268428912, 10.703290937, 23.177877285, 54.586816547, 29.837566478, 0, 42.186261181,
      20.264118424, 4.475796987, 12.423179667,
    ],
    azimuths: [90, 90, 90, 90, 90, 90, 270, 270, 270, 270],
  },
  {
    tilts: [
      6.830432442, 35.570527903, 69.988776342, 54.586816547, 29.837566478, 0, 42.186261181,
      71.935701973, 13.626524728, 43.499947639,
    ],
    azimuths: [90, 90, 90, 90, 90, 90, 270, 270, 270, 270],
  },
  {
    tilts: [
      3.405095523, 16.330992865, 38.804958386, 54.586816547, 29.837566478, 0, 42.186261181,
      32.759797448, 6.732702229, 19.078227109,
    ],
    azimuths: [90, 90, 90, 90, 90, 270, 270, 270, 270, 270],
  },
  {
    tilts: [
      34.895570542, 21.115802971, 38.288503348, 56.407731548, 33.961492082, 20, 43.864320271,
      32.626697485, 27.209495425, 61.975679326,
    ],
    azimuths: [
      121.454752833, 160.471760044, 117.455297774, 103.989876803, 122.710269231, 180, 247.747268202,
      235.351482872, 224.933996847, 258.829770567,
    ],
  },
  {
    tilts: [
      55.6072549, 38.301226458, 10.674476749, 15.126616396, 22.555999889, 22.52113695, 28.713680197,
      32.10203818, 45.992897991, 10.206064938,
    ],
    azimuths: [
      6.932550137, 12.900513786, 69.303908694, 139.285375271, 154.879907958, 154.833688422,
      161.223019316, 16.323901762, 9.806380252, 78.347136783,
    ],
  },
  {
    tilts: [
      72.770603437, 72.770603437, 34.774788139, 71.652109523, 48.868545836, 33.026708767,
      32.969046358, 57.619584118, 46.046268018, 31.441153401,
    ],
    azimuths: [
      145.314104816, 145.314104816, 191.250931917, 146.038925756, 165.279134359, 197.639794151,
      252.114959986, 293.523421268, 281.176226379, 244.208826171,
    ],
  },
] as const

/**
 * pvlib 0.16.1's `irradiance.aoi` of a surface that faces the sun, tilted the sun's zenith angle up
 * to the stop and level below 5 degrees of elevation, as [stop, sun elevation, sun azimuth, angle of
 * incidence]
 */
const PVLIB_DUAL_AXIS_AOI = [
  [60, 2.0, 75, 88.0],
  [60, 4.9, 101, 85.1],
  [60, 5.0, 110, 25.0],
  [60, 10.0, 95, 20.0],
  [60, 22.0, 120, 8.0],
  [60, 35.0, 160, 0.000000854],
  [60, 50.0, 180, 0.000000854],
  [60, 62.0, 210, 0.0],
  [60, 75.0, 250, 0.0],
  [60, 88.0, 300, 0.0],
  [60, 30.0, 0, 0.0],
  [60, 12.0, 350, 18.0],
  [80, 2.0, 75, 88.0],
  [80, 4.9, 101, 85.1],
  [80, 5.0, 110, 5.0],
  [80, 10.0, 95, 0.000000854],
  [80, 22.0, 120, 0.0],
  [80, 35.0, 160, 0.000000854],
  [80, 50.0, 180, 0.000000854],
  [80, 62.0, 210, 0.0],
  [80, 75.0, 250, 0.0],
  [80, 88.0, 300, 0.0],
  [80, 30.0, 0, 0.0],
  [80, 12.0, 350, 0.0],
] as const

describe('surfaceOrientation against pvlib', () => {
  it('stands every row where calc_surface_orientation puts it, the sloped ones included', () => {
    let tilted = 0
    PVLIB_BACKTRACKING.forEach((row, rowIndex) => {
      const array = makeArray(
        { collectorWidthM: 2 as Meters, pitchM: (2 / row.gcr) as Meters },
        {
          mode: row.axisTiltDeg === 0 ? 'single-axis-horizontal-ns' : 'single-axis-tilted',
          axisTiltDeg: row.axisTiltDeg as Degrees,
          axisAzimuthDeg: row.axisAzimuthDeg as Degrees,
          maxRotationDeg: row.maxRotationDeg as Degrees,
          backtracking: true,
        },
      )
      const wanted = PVLIB_SURFACES[rowIndex]
      PVLIB_SUNS.forEach(([zenith, azimuth], index) => {
        const pose = surfaceOrientation(
          array,
          (90 - zenith) as Degrees,
          azimuth as Degrees,
          NO_SITE_LATITUDE_DEG,
        )
        const tilt = wanted?.tilts[index] ?? Number.NaN
        expect(pose.tiltDeg).toBeCloseTo(tilt, 8)
        if (tilt > 1e-6) {
          const off =
            ((((pose.surfaceAzimuthDeg - (wanted?.azimuths[index] ?? Number.NaN) + 180) % 360) +
              360) %
              360) -
            180
          expect(Math.abs(off)).toBeLessThan(1e-8)
        }
        if (row.axisTiltDeg > 0) tilted += 1
      })
    })
    expect(tilted).toBe(30)
  })

  it('faces a dual-axis panel at the sun within its stop and lays it level below its lowest elevation', () => {
    let facing = 0
    let level = 0
    for (const [stop, elevation, azimuth, aoi] of PVLIB_DUAL_AXIS_AOI) {
      const array = makeArray(
        {},
        { mode: 'dual-axis', maxRotationDeg: stop as Degrees, minElevationDeg: 5 as Degrees },
      )
      const pose = surfaceOrientation(
        array,
        elevation as Degrees,
        azimuth as Degrees,
        NO_SITE_LATITUDE_DEG,
      )
      const zenith = (90 - elevation) * DEG_TO_RAD
      const tilt = pose.tiltDeg * DEG_TO_RAD
      // the cosine of the angle, since the angle itself isn't well conditioned near 0
      const cosAoi =
        Math.cos(tilt) * Math.cos(zenith) +
        Math.sin(tilt) *
          Math.sin(zenith) *
          Math.cos(azimuth * DEG_TO_RAD - pose.surfaceAzimuthDeg * DEG_TO_RAD)
      expect(Math.abs(cosAoi - Math.cos(aoi * DEG_TO_RAD))).toBeLessThan(1e-12)
      if (elevation >= 5 && 90 - elevation <= stop) {
        expect(aoi).toBeLessThan(1e-5)
        facing += 1
      }
      if (elevation < 5) {
        expect(pose.tiltDeg).toBe(0)
        level += 1
      }
    }
    // the suns within the stop of overhead, 6 at a stop of 60 and 9 at 80, and the 2 below the
    // lowest elevation at each
    expect([facing, level]).toEqual([15, 4])
  })

  it('rests a dual-axis panel square to its rows, holds its stop and writes the facing in 0 to 360', () => {
    const array = makeArray(
      { rowAzimuthDeg: 180 as Degrees },
      { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
    )
    const at = (elevation: number, azimuth: number) =>
      surfaceOrientation(array, elevation as Degrees, azimuth as Degrees, NO_SITE_LATITUDE_DEG)
    // rows running along 180, so a level panel faces 270
    expect(at(-90, 0).tiltDeg).toBe(0)
    expect(at(-90, 0).surfaceAzimuthDeg).toBeCloseTo(270, 12)
    expect(at(8, 305).tiltDeg).toBe(60)
    expect(at(8, 305).surfaceAzimuthDeg).toBeCloseTo(305, 12)
    expect(at(40, -55).surfaceAzimuthDeg).toBeCloseTo(305, 12)
  })
})

describe('panelSnapshot', () => {
  const fixed = makeArray(
    {},
    { mode: 'fixed', tiltDeg: 0 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
  )

  const snapshotOf = (array: PvArray, elevationDeg: number, azimuthDeg: number) =>
    panelSnapshot(
      [array],
      0 as EpochMillis,
      elevationDeg as Degrees,
      azimuthDeg as Degrees,
      NO_SITE_LATITUDE_DEG,
    )

  it('produces rowCount x modulesPerRow panels, each with 4 corners', () => {
    const snapshot = snapshotOf(fixed, 45, 180)
    expect(snapshot.panels).toHaveLength(3 * 2)
    for (const panel of snapshot.panels) expect(panel.corners.vertices).toHaveLength(4)
  })

  it('gives each panel the normal of the plane its corners span, whichever way its row runs', () => {
    // rows square to the facing both ways, then turned off it, and last one that runs along it
    for (const rowAzimuthDeg of [90, 270, 60, 45, 10, 135, 250, 0]) {
      for (const tiltDeg of [5, 30, 90]) {
        const array = rawArray(
          { rowAzimuthDeg: rowAzimuthDeg as Degrees },
          { mode: 'fixed', tiltDeg: tiltDeg as Degrees, surfaceAzimuthDeg: 180 as Degrees },
        )
        for (const panel of snapshotOf(array, 45, 180).panels) {
          const own = planeNormal(panel.corners.vertices)
          const handed = [panel.normal.x, panel.normal.y, panel.normal.z]
          const label = `row ${rowAzimuthDeg}, tilt ${tiltDeg}`
          expect(Math.hypot(...handed), label).toBeCloseTo(1, 12)
          const along = own.reduce((sum, c, axis) => sum + c * (handed[axis] ?? 0), 0)
          expect(Math.abs(along), label).toBeCloseTo(1, 12)
          expect(panel.normal.z, label).toBeGreaterThanOrEqual(0)
        }
      }
    }
  })

  it('points normals straight up at tilt 0', () => {
    const snapshot = snapshotOf(fixed, 45, 180)
    for (const panel of snapshot.panels) {
      expect(panel.normal.x).toBeCloseTo(0, 9)
      expect(panel.normal.y).toBeCloseTo(0, 9)
      expect(panel.normal.z).toBeCloseTo(1, 9)
    }
  })

  it('places the lower edge of every panel exactly at clearanceHeightM', () => {
    const snapshot = snapshotOf(fixed, 45, 180)
    for (const panel of snapshot.panels) {
      const [lowerA, lowerB] = panel.corners.vertices
      expect(lowerA?.zM).toBeCloseTo(3, 12)
      expect(lowerB?.zM).toBeCloseTo(3, 12)
    }
    expect(edgeReachM(fixed).lowerM).toBeCloseTo(3, 12)
    expect(minClearanceHeightM(fixed)).toBe(0)
  })

  it('turns a tracker about its axis at clearanceHeightM', () => {
    const tracker = makeArray(
      {},
      { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
    )
    // 10 degrees of elevation wants 80 of tilt, and the stop holds it at 60: half the 2 m
    // collector times sin 60 either side of the 3 m axis
    const halfRise = Math.sin(60 * DEG_TO_RAD)
    const snapshot = snapshotOf(tracker, 10, 180)
    for (const panel of snapshot.panels) {
      const heights = panel.corners.vertices.map((vertex) => vertex.zM)
      expect(Math.min(...heights)).toBeCloseTo(3 - halfRise, 12)
      expect(Math.max(...heights)).toBeCloseTo(3 + halfRise, 12)
    }
    expect(edgeReachM(tracker).lowerM).toBeCloseTo(3 - halfRise, 12)
    expect(minClearanceHeightM(tracker)).toBeCloseTo(halfRise, 12)
    expect(derivedArrayMetrics(tracker).maxHeightM).toBeCloseTo(3 + halfRise, 12)
  })

  /**
   * The shape of the array, at a tilt where the two horizontal axes can be told apart.
   *
   * Everything above this runs at tilt 0, where the facing direction is multiplied by `cos(0) = 1`
   * into a zero-length span and drops out of the arithmetic entirely. That's exactly the pose in
   * which the bug these tests pin can't appear: `panelSnapshot` with the along-row and across-row
   * axes exchanged. The closed forms are tested against published values without ever being
   * rasterized, and the Rust parity sweep holds two implementations to each other, so neither
   * catches a swap that both implementations share.
   *
   * The array below is deliberately anisotropic: pitch 5, module length 5, collector width 2.
   * Confusing the axes moves every number in it
   */
  describe('the two horizontal axes, at a tilt that can tell them apart', () => {
    const tilted = makeArray(
      { rowAzimuthDeg: 90 as Degrees },
      { mode: 'fixed', tiltDeg: 30 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
    )
    const panels = snapshotOf(tilted, 45, 180).panels
    const spread = (values: readonly number[]): number => Math.max(...values) - Math.min(...values)
    const xs = (index: number) => panels[index]?.corners.vertices.map((v) => v.xM) ?? []
    const ys = (index: number) => panels[index]?.corners.vertices.map((v) => v.yM) ?? []

    it('steps the rows across them, along the direction the modules face', () => {
      // rows run east-west, so they step north-south, one pitch at a time
      const rowOf = (row: number) =>
        panels.find((p) => p.rowIndex === row && p.columnIndex === 0)?.corners.vertices[0]
      const first = rowOf(0)
      const second = rowOf(1)
      expect(first).toBeDefined()
      expect(second).toBeDefined()
      expect((second?.xM ?? 0) - (first?.xM ?? 0)).toBeCloseTo(0, 12)
      expect(Math.abs((second?.yM ?? 0) - (first?.yM ?? 0))).toBeCloseTo(5, 12)
    })

    it('gives a tilted panel its whole collector width across the rows', () => {
      // 2 m of collector at 30 degrees covers 2 cos 30 = 1.732 m of ground across the pitch,
      // and that span is the only thing standing between one row and the next
      for (let i = 0; i < panels.length; i += 1) {
        expect(
          spread(ys(i)),
          'a panel with no width across its own pitch shades nothing',
        ).toBeCloseTo(2 * Math.cos((30 * Math.PI) / 180), 12)
      }
    })

    it('lays the modules of a row end to end', () => {
      // 10 m of row over 2 modules is 5 m each, so a module spans 5 m along the row and
      // consecutive ones sit 5 m apart: touching end to end
      for (let i = 0; i < panels.length; i += 1) expect(spread(xs(i))).toBeCloseTo(5, 12)
      const a = panels.find((p) => p.rowIndex === 0 && p.columnIndex === 0)
      const b = panels.find((p) => p.rowIndex === 0 && p.columnIndex === 1)
      const center = (p: typeof a) =>
        (p?.corners.vertices.reduce((sum, v) => sum + v.xM, 0) ?? 0) /
        (p?.corners.vertices.length ?? 1)
      expect(Math.abs(center(b) - center(a))).toBeCloseTo(5, 12)
    })
  })
})

const planeNormal = (corners: readonly { xM: number; yM: number; zM: number }[]) => {
  const [a, b, , d] = corners
  if (a === undefined || b === undefined || d === undefined) throw new Error('a corner is missing')
  const u = [b.xM - a.xM, b.yM - a.yM, b.zM - a.zM] as const
  const w = [d.xM - a.xM, d.yM - a.yM, d.zM - a.zM] as const
  const normal = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
  const length = Math.hypot(...normal)
  return normal.map((component) => component / length)
}

const lengthOf = (from: { xM: number; yM: number; zM: number }, to: typeof from): number =>
  Math.hypot(to.xM - from.xM, to.yM - from.yM, to.zM - from.zM)

/**
 * A row on a sloped axis stands with the low end of its axis at the clearance height, and the high
 * end climbs the row's length times the sine of the axis tilt. These are `crates/agv-sim/tests/
 * geometry_spec.rs`'s tests of the same rows, on this file's array: 2 m of collector, 10 m rows of
 * two modules, the axis 3 m up
 */
describe('a sloped axis', () => {
  const sloped = (axisTiltDeg: number, axisAzimuthDeg: number, stopDeg = 60): PvArray =>
    makeArray(
      { rowAzimuthDeg: axisAzimuthDeg as Degrees },
      {
        mode: 'single-axis-tilted',
        axisTiltDeg: axisTiltDeg as Degrees,
        axisAzimuthDeg: axisAzimuthDeg as Degrees,
        maxRotationDeg: stopDeg as Degrees,
        backtracking: false,
      },
    )
  const posed = (array: PvArray, elevationDeg: number, azimuthDeg: number) =>
    panelSnapshot(
      [array],
      0 as EpochMillis,
      elevationDeg as Degrees,
      azimuthDeg as Degrees,
      NO_SITE_LATITUDE_DEG,
    ).panels
  const heights = (panels: ReturnType<typeof posed>): [number, number] => {
    const all = panels.flatMap((panel) => panel.corners.vertices.map((vertex) => vertex.zM))
    return [Math.min(...all), Math.max(...all)]
  }
  const climb = 10 * Math.sin(20 * DEG_TO_RAD)
  const swing = Math.cos(20 * DEG_TO_RAD) * Math.sin(60 * DEG_TO_RAD)

  it('has its low end at the clearance and its high end the climb above it, at rest and at the stop', () => {
    for (const axisAzimuthDeg of [180, 0, 90, 225]) {
      const array = sloped(20, axisAzimuthDeg)
      // the sun below the horizon, so the row lies at rest
      const [low, high] = heights(posed(array, -90, 0))
      expect(low).toBeCloseTo(3, 12)
      expect(high).toBeCloseTo(3 + climb, 12)
      // a low sun either side turns the row to its stop each way
      for (const sunAzimuth of [axisAzimuthDeg + 90, axisAzimuthDeg - 90]) {
        const pose = surfaceOrientation(
          array,
          5 as Degrees,
          sunAzimuth as Degrees,
          NO_SITE_LATITUDE_DEG,
        )
        expect(Math.abs(pose.rotationDeg)).toBeCloseTo(60, 12)
        const [lowest, highest] = heights(posed(array, 5, sunAzimuth))
        expect(lowest).toBeCloseTo(3 - swing, 12)
        expect(highest).toBeCloseTo(3 + climb + swing, 12)
      }
      expect(edgeReachM(array).lowerM).toBeCloseTo(3 - swing, 12)
      expect(edgeReachM(array).upperM).toBeCloseTo(3 + climb + swing, 12)
      expect(derivedArrayMetrics(array).maxHeightM).toBeCloseTo(3 + climb + swing, 12)
      // the axis has to stand as high as its low end dips at the stop
      expect(minClearanceHeightM(array)).toBeCloseTo(swing, 12)
    }
    // a level axis has no climb
    const level = makeArray(
      {},
      {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: 0 as Degrees,
        axisAzimuthDeg: 180 as Degrees,
        maxRotationDeg: 60 as Degrees,
        backtracking: false,
      },
    )
    expect(edgeReachM(level).upperM).toBe(3 + Math.sin(60 * DEG_TO_RAD))
  })

  it('projects its whole collector width across the rows, since it rests level across them', () => {
    for (const axisTiltDeg of [20, -15, 45]) {
      const metrics = derivedArrayMetrics(sloped(axisTiltDeg, 180))
      expect(metrics.groundCoverRatio).toBe(2 / 5)
      expect(metrics.projectedGroundCoverRatio).toBe(metrics.groundCoverRatio)
    }
    const fixed = makeArray(
      {},
      { mode: 'fixed', tiltDeg: 30 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
    )
    expect(derivedArrayMetrics(fixed).projectedGroundCoverRatio).toBeCloseTo(
      0.4 * Math.cos(30 * DEG_TO_RAD),
      15,
    )
  })

  it('lies shorter in plan by the cosine of the axis tilt, centered where the row is, and descends toward its azimuth', () => {
    for (const [axisAzimuthDeg, along] of [
      [180, [0, -1]],
      [90, [1, 0]],
      [0, [0, 1]],
    ] as const) {
      const panels = posed(sloped(20, axisAzimuthDeg), -90, 0)
      const across = [-along[1], along[0]] as const
      for (const row of [0, 1, 2]) {
        const corners = panels
          .filter((panel) => panel.rowIndex === row)
          .flatMap((panel) => panel.corners.vertices)
        const reach = (direction: readonly [number, number]) => {
          const values = corners.map((v) => v.xM * direction[0] + v.yM * direction[1])
          return [Math.min(...values), Math.max(...values)] as const
        }
        const [low, high] = reach(along)
        expect(high - low).toBeCloseTo(10 * Math.cos(20 * DEG_TO_RAD), 12)
        expect((low + high) / 2).toBeCloseTo(0, 12)
        const [near, far] = reach(across)
        expect(far - near).toBeCloseTo(2, 12)
        // the three rows stand 5 m apart, on the side the rows' own direction says
        expect((near + far) / 2).toBeCloseTo(-(row - 1) * 5, 12)
      }
      const all = panels.flatMap((panel) => panel.corners.vertices)
      const lowest = all.reduce((a, b) => (b.zM < a.zM ? b : a))
      const highest = all.reduce((a, b) => (b.zM > a.zM ? b : a))
      // the low end is the end the axis points to, whichever way that is
      expect(
        (lowest.xM - highest.xM) * along[0] + (lowest.yM - highest.yM) * along[1],
      ).toBeGreaterThan(0)
    }
  })

  it('lays every quad in the plane of its pose, a module long and the collector wide', () => {
    let checked = 0
    for (const [axisTilt, axisAzimuthDeg] of [
      [20, 180],
      [20, 0],
      [10, 90],
      [30, 225],
      [-15, 180],
    ] as const) {
      const array = sloped(axisTilt, axisAzimuthDeg)
      for (const [elevation, azimuth] of [
        [5, 70],
        [20, 100],
        [45, 150],
        [60, 180],
        [35, 235],
        [10, 290],
        [70, 10],
        [-5, 0],
      ] as const) {
        const pose = surfaceOrientation(
          array,
          elevation as Degrees,
          azimuth as Degrees,
          NO_SITE_LATITUDE_DEG,
        )
        const tilt = pose.tiltDeg * DEG_TO_RAD
        const facing = pose.surfaceAzimuthDeg * DEG_TO_RAD
        const want = [
          Math.sin(facing) * Math.sin(tilt),
          Math.cos(facing) * Math.sin(tilt),
          Math.cos(tilt),
        ]
        for (const panel of posed(array, elevation, azimuth)) {
          const [a, b, , d] = panel.corners.vertices
          if (a === undefined || b === undefined || d === undefined)
            throw new Error('a corner is missing')
          const normal = planeNormal(panel.corners.vertices)
          want.forEach((component, axis) => {
            expect(normal[axis]).toBeCloseTo(component, 12)
            expect([panel.normal.x, panel.normal.y, panel.normal.z][axis]).toBeCloseTo(
              component,
              12,
            )
          })
          // a module is 5 m of axis, the collector 2 m, and the corners make a rectangle
          expect(lengthOf(a, b)).toBeCloseTo(5, 12)
          expect(lengthOf(a, d)).toBeCloseTo(2, 12)
          const dot =
            (b.xM - a.xM) * (d.xM - a.xM) +
            (b.yM - a.yM) * (d.yM - a.yM) +
            (b.zM - a.zM) * (d.zM - a.zM)
          expect(Math.abs(dot)).toBeLessThan(1e-12)
          checked += 1
        }
      }
    }
    expect(checked).toBe(5 * 8 * 6)
  })
})

/**
 * A dual-axis column turns about its own center, which stands on the row line at the clearance
 * height, so the mean of its four corners is that point whatever the turn. Its horizontal edge is a
 * module long and square to the way it faces, which is the sun's azimuth while it tracks, its slope
 * runs the collector width down toward the sun, and the plane the corners span has the pose's normal
 */
describe('a dual-axis column', () => {
  const dual = makeArray(
    { rowAzimuthDeg: 90 as Degrees, rowCount: 2, modulesPerRow: 4 },
    { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
  )

  it('turns about its own center, square to the sun', () => {
    let tracking = 0
    for (const [elevation, azimuth] of [
      [60, 180],
      [35, 120],
      [35, 250],
      [20, 90],
      [12, 280],
      [45, 0],
      [7, 355],
      [3, 80],
      [-20, 10],
    ] as const) {
      const pose = surfaceOrientation(
        dual,
        elevation as Degrees,
        azimuth as Degrees,
        NO_SITE_LATITUDE_DEG,
      )
      const facing = pose.surfaceAzimuthDeg * DEG_TO_RAD
      const tilt = pose.tiltDeg * DEG_TO_RAD
      const panels = panelSnapshot(
        [dual],
        0 as EpochMillis,
        elevation as Degrees,
        azimuth as Degrees,
        NO_SITE_LATITUDE_DEG,
      ).panels
      expect(panels).toHaveLength(2 * 4)
      for (const panel of panels) {
        const vertices = panel.corners.vertices
        const [lowerA, lowerB, , upperA] = vertices
        if (lowerA === undefined || lowerB === undefined || upperA === undefined) {
          throw new Error('a corner is missing')
        }
        // rows run east to west, a column is 2.5 m of a 10 m row, and the two rows stand 5 m apart
        const centerX = (panel.columnIndex - 1.5) * 2.5
        const centerY = -(panel.rowIndex - 0.5) * 5
        const mean = (pick: (v: (typeof vertices)[number]) => number) =>
          vertices.reduce((sum, v) => sum + pick(v), 0) / 4
        expect(mean((v) => v.xM)).toBeCloseTo(centerX, 12)
        expect(mean((v) => v.yM)).toBeCloseTo(centerY, 12)
        expect(mean((v) => v.zM)).toBeCloseTo(3, 12)
        // the horizontal edge: a module long, level, and square to the way the column faces
        const edge = [lowerB.xM - lowerA.xM, lowerB.yM - lowerA.yM]
        expect(Math.hypot(edge[0] ?? 0, edge[1] ?? 0)).toBeCloseTo(2.5, 12)
        expect(Math.abs(lowerB.zM - lowerA.zM)).toBeLessThan(1e-15)
        expect(
          Math.abs((edge[0] ?? 0) * Math.sin(facing) + (edge[1] ?? 0) * Math.cos(facing)),
        ).toBeLessThan(1e-12)
        // the slope: the collector's width, down toward the side the column faces
        const slope = [lowerA.xM - upperA.xM, lowerA.yM - upperA.yM, lowerA.zM - upperA.zM] as const
        expect(Math.hypot(...slope)).toBeCloseTo(2, 12)
        expect(slope[2]).toBeCloseTo(-2 * Math.sin(tilt), 12)
        expect(slope[0] * Math.sin(facing) + slope[1] * Math.cos(facing)).toBeCloseTo(
          2 * Math.cos(tilt),
          12,
        )
        const normal = planeNormal(vertices)
        const want = [
          Math.sin(facing) * Math.sin(tilt),
          Math.cos(facing) * Math.sin(tilt),
          Math.cos(tilt),
        ]
        want.forEach((component, axis) => {
          expect(normal[axis]).toBeCloseTo(component, 12)
          expect([panel.normal.x, panel.normal.y, panel.normal.z][axis]).toBeCloseTo(component, 12)
        })
      }
      if (elevation >= 5) {
        // facing the sun's own azimuth
        const off = ((pose.surfaceAzimuthDeg - azimuth + 540) % 360) - 180
        expect(Math.abs(off)).toBeLessThan(1e-9)
        tracking += 1
      } else {
        // level, square to the rows it stands in: rows run along 90, so it faces 180
        expect(pose.tiltDeg).toBe(0)
        expect(pose.surfaceAzimuthDeg).toBeCloseTo(180, 12)
      }
    }
    expect(tracking).toBe(7)
  })
})

/**
 * The crop-favoring schedule, swept as `crates/agv-sim/tests/geometry_spec.rs` sweeps the Rust's:
 * suns built from an hour angle, a declination and a latitude at a northern and a southern site,
 * on rows along an axis pointing north or south, on each schedule, with backtracking off and on
 */
describe('the crop-favoring schedule', () => {
  /** The (latitude, longitude) of the Rutgers trial's township, and of Canberra, a southern site */
  const SITES = [
    [39.495, -75.217],
    [-35.281, 149.13],
  ] as const
  /** The Rutgers trial's stop */
  const STOP_DEG = 60
  /** As (track from, track until): Valle et al. 2017's default, mornings until 10, and all day */
  const SCHEDULES = [
    [11, 15],
    [10, 24],
    [12, 12],
  ] as const

  interface Vector {
    readonly x: number
    readonly y: number
    readonly z: number
  }

  /** The unit vector toward a sun in east, north and up, from its hour angle and declination */
  const sunAt = (hourAngleDeg: number, declinationDeg: number, latitudeDeg: number): Vector => {
    const h = hourAngleDeg * DEG_TO_RAD
    const d = declinationDeg * DEG_TO_RAD
    const lat = latitudeDeg * DEG_TO_RAD
    return {
      x: -Math.cos(d) * Math.sin(h),
      y: Math.cos(lat) * Math.sin(d) - Math.sin(lat) * Math.cos(d) * Math.cos(h),
      z: Math.sin(lat) * Math.sin(d) + Math.cos(lat) * Math.cos(d) * Math.cos(h),
    }
  }

  interface Case {
    readonly latitudeDeg: DegreesLatitude
    readonly axisAzimuthDeg: number
    /** Whether the hour the sun was built from lies in the schedule's tracking window */
    readonly tracks: boolean
    readonly sun: Vector
    readonly elevationDeg: Degrees
    readonly azimuthDeg: Degrees
    readonly cropFavoring: PvArray
    /** "Single axis, horizontal N-S" on the same axis, stop and backtracking flag */
    readonly horizontal: PvArray
  }

  // each site's suns through a year: seven declinations from solstice to solstice and hour angles
  // 2.5 degrees apart, set half a step off the meridian, so no sun stands straight along a
  // north-south axis or on a schedule's edge
  const cases: Case[] = []
  for (const [latitudeDeg] of SITES) {
    for (const axisAzimuthDeg of [0, 180]) {
      for (const [from, until] of SCHEDULES) {
        for (const backtracking of [false, true]) {
          const axis = {
            axisTiltDeg: 0 as Degrees,
            axisAzimuthDeg: axisAzimuthDeg as Degrees,
            maxRotationDeg: STOP_DEG as Degrees,
            backtracking,
          }
          // on rows that run along the axis, as the planner keeps them
          const rows = { rowAzimuthDeg: axisAzimuthDeg as Degrees }
          const cropFavoring = makeArray(rows, {
            ...axis,
            mode: 'single-axis-crop-favoring',
            trackFromSolarHour: from,
            trackUntilSolarHour: until,
          })
          const horizontal = makeArray(rows, { ...axis, mode: 'single-axis-horizontal-ns' })
          for (const declinationDeg of [-23.44, -16, -8, 0, 8, 16, 23.44]) {
            for (let step = 0; step < 144; step += 1) {
              const hourAngleDeg = -178.75 + 2.5 * step
              const sun = sunAt(hourAngleDeg, declinationDeg, latitudeDeg)
              if (sun.z <= 0) continue
              const hour = 12 + hourAngleDeg / 15
              cases.push({
                latitudeDeg: latitudeDeg as DegreesLatitude,
                axisAzimuthDeg,
                tracks: from <= hour && hour < until,
                sun,
                elevationDeg: (Math.atan2(sun.z, Math.hypot(sun.x, sun.y)) / DEG_TO_RAD) as Degrees,
                azimuthDeg: ((Math.atan2(sun.x, sun.y) / DEG_TO_RAD + 360) % 360) as Degrees,
                cropFavoring,
                horizontal,
              })
            }
          }
        }
      }
    }
  }

  /**
   * A vector's reach across the rows, toward the side the axis azimuth plus 90 degrees points to
   */
  const across = (c: Case, v: Vector): number =>
    v.x * Math.sin((c.axisAzimuthDeg + 90) * DEG_TO_RAD) +
    v.y * Math.cos((c.axisAzimuthDeg + 90) * DEG_TO_RAD)

  /**
   * How far the sun stands from straight up seen along the axis, the turn that faces it squarely
   */
  const offVerticalDeg = (c: Case): number =>
    Math.atan2(Math.abs(across(c, c.sun)), c.sun.z) / DEG_TO_RAD

  const firstPanel = (c: Case) => {
    const [panel] = panelSnapshot(
      [c.cropFavoring],
      0 as EpochMillis,
      c.elevationDeg,
      c.azimuthDeg,
      c.latitudeDeg,
    ).panels
    if (panel === undefined) throw new Error('the fixture array has no panels')
    return panel
  }

  it("lays the panels along the sun's rays in the edge-on hours, wherever the stop allows", () => {
    // edge-on poses turned each way, so mornings and afternoons both count
    let turnedNegative = 0
    let turnedPositive = 0
    for (const c of cases) {
      if (c.tracks || 90 - offVerticalDeg(c) > STOP_DEG - 1e-6) continue
      // the plane through the corners the shadows are cast from
      const [a, b, , d] = firstPanel(c).corners.vertices
      if (a === undefined || b === undefined || d === undefined)
        throw new Error('a corner is missing')
      const u = { x: b.xM - a.xM, y: b.yM - a.yM, z: b.zM - a.zM }
      const w = { x: d.xM - a.xM, y: d.yM - a.yM, z: d.zM - a.zM }
      const normal = {
        x: u.y * w.z - u.z * w.y,
        y: u.z * w.x - u.x * w.z,
        z: u.x * w.y - u.y * w.x,
      }
      const along =
        (normal.x * c.sun.x + normal.y * c.sun.y + normal.z * c.sun.z) /
        Math.hypot(normal.x, normal.y, normal.z)
      expect(Math.abs(along)).toBeLessThan(1e-9)
      if (trackerRotationDeg(c.cropFavoring, c.elevationDeg, c.azimuthDeg, c.latitudeDeg) > 0) {
        turnedPositive += 1
      } else {
        turnedNegative += 1
      }
    }
    expect(turnedNegative).toBeGreaterThan(1000)
    expect(turnedPositive).toBeGreaterThan(1000)
  })

  it('holds the stop on the side away from the sun where the edge-on pose lies past it', () => {
    let held = 0
    for (const c of cases) {
      if (c.tracks || 90 - offVerticalDeg(c) <= STOP_DEG + 1e-6) continue
      const panel = firstPanel(c)
      expect(panel.tiltDeg).toBeCloseTo(STOP_DEG, 9)
      expect(across(c, panel.normal) * across(c, c.sun)).toBeLessThan(0)
      held += 1
    }
    expect(held).toBeGreaterThan(1000)
    // a sun straight along the axis, at an azimuth of 0 or -0, counts on the positive side, so the
    // row holds the negative stop
    const alongTheAxis = makeArray(
      { rowAzimuthDeg: 0 as Degrees },
      {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: 0 as Degrees,
        axisAzimuthDeg: 0 as Degrees,
        maxRotationDeg: STOP_DEG as Degrees,
        backtracking: false,
        trackFromSolarHour: 12,
        trackUntilSolarHour: 12,
      },
    )
    for (const azimuth of [0, -0]) {
      const rotation = trackerRotationDeg(
        alongTheAxis,
        45 as Degrees,
        azimuth as Degrees,
        SITES[1][0] as DegreesLatitude,
      )
      expect(rotation).toBeCloseTo(-STOP_DEG, 12)
    }
  })

  // the horizontal mode on the same axis, with the same stop and backtracking flag
  it('poses in the tracking hours as "Single axis, horizontal N-S" does', () => {
    let tracking = 0
    for (const c of cases) {
      if (!c.tracks) continue
      const pose = (array: PvArray) =>
        surfaceOrientation(array, c.elevationDeg, c.azimuthDeg, c.latitudeDeg)
      // one code path for both, so the two poses are held equal to the bit
      expect(pose(c.cropFavoring)).toEqual(pose(c.horizontal))
      tracking += 1
    }
    expect(tracking).toBeGreaterThan(1000)
  })

  /**
   * Solar time read off the sun's direction is the hour angle the sun-position code made that
   * direction from, at 15 degrees to the hour: every hour of 2021 at its half past, night
   * included. The SPA reports the topocentric hour angle, the one its elevation and azimuth come
   * from
   */
  it("reads solar time off the sun's direction as the hour angle of the planner's sun", () => {
    let worstHours = 0
    for (const [latitudeDeg, longitudeDeg] of SITES) {
      const observer = {
        location: {
          latitudeDeg: latitudeDeg as DegreesLatitude,
          longitudeDeg: longitudeDeg as DegreesLongitude,
        },
        elevationM: 0 as Meters,
        pressureMb: 1013.25 as Millibars,
        temperatureC: 12 as Celsius,
      }
      for (let hour = 0; hour < 8760; hour += 1) {
        const utcMillis = (Date.UTC(2021, 0, 1) + (hour + 0.5) * 3_600_000) as EpochMillis
        const sample = spaPosition(utcMillis, observer)
        const read = solarTimeHours(
          sample.geometricElevationDeg,
          sample.azimuthDeg,
          observer.location.latitudeDeg,
        )
        // the SPA's hour angle runs from 0 to 360, so the two meet on a 24-hour circle
        const gap = ((((read - (12 + sample.hourAngleDeg / 15) + 12) % 24) + 24) % 24) - 12
        worstHours = Math.max(worstHours, Math.abs(gap))
      }
    }
    // this and the Rust's twin both measured 7.1e-15 hours, and 1e-12 leaves room for another libm
    expect(worstHours).toBeLessThan(1e-12)
  })
})

describe('sceneExtent', () => {
  const fixed = makeArray(
    {},
    { mode: 'fixed', tiltDeg: 0 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
  )
  const m = (value: number): Meters => value as Meters
  const ring = (minX: number, minY: number, maxX: number, maxY: number) => [
    { xM: m(minX), yM: m(minY) },
    { xM: m(maxX), yM: m(minY) },
    { xM: m(maxX), yM: m(maxY) },
    { xM: m(minX), yM: m(maxY) },
  ]

  it('is the panels and beds plus the margin when no plot ring is given', () => {
    const bed = { exterior: ring(20, -1, 24, 1), holes: [] }
    const extent = sceneExtent([fixed], [bed], m(5))
    expect(extent.maxXM).toBeCloseTo(29, 9)
    expect(extent.minYM).toBeCloseTo(-11, 9)
  })

  it("reaches every edge of the plot the panels and beds don't, with no margin on it", () => {
    const bed = { exterior: ring(20, -1, 24, 1), holes: [] }
    const plot = ring(-40, -3, 22, 30)
    const extent = sceneExtent([fixed], [bed], m(5), plot)
    // the plot's own west edge and north edge, exactly
    expect(extent.minXM).toBeCloseTo(-40, 9)
    expect(extent.maxYM).toBeCloseTo(30, 9)
    // the bed plus the margin still wins east, and the panels plus the margin south
    expect(extent.maxXM).toBeCloseTo(29, 9)
    expect(extent.minYM).toBeCloseTo(-11, 9)
  })

  it('is the plot alone, with nothing built on it yet', () => {
    const extent = sceneExtent([], [], m(5), ring(-16, -12, 16, 12))
    expect(extent.minXM).toBeCloseTo(-16, 9)
    expect(extent.maxXM).toBeCloseTo(16, 9)
    expect(extent.minYM).toBeCloseTo(-12, 9)
    expect(extent.maxYM).toBeCloseTo(12, 9)
  })
})

describe('gridForExtent', () => {
  it('covers the extent exactly at the requested cell size', () => {
    const extent: Extent2D = {
      minXM: 0 as Meters,
      minYM: 0 as Meters,
      maxXM: 100 as Meters,
      maxYM: 50 as Meters,
    }
    const grid = gridForExtent(extent, 1 as Meters)
    expect(grid.cellSizeM).toBeCloseTo(1, 12)
    expect(grid.cols).toBe(100)
    expect(grid.rows).toBe(50)
    expect(grid.extent.maxXM).toBeCloseTo(100, 9)
    expect(grid.extent.maxYM).toBeCloseTo(50, 9)
  })

  it('honors the 1024 cell cap by growing the cell size', () => {
    const extent: Extent2D = {
      minXM: 0 as Meters,
      minYM: 0 as Meters,
      maxXM: 5000 as Meters,
      maxYM: 5000 as Meters,
    }
    const grid = gridForExtent(extent, 1 as Meters)
    expect(grid.cols).toBeLessThanOrEqual(1024)
    expect(grid.rows).toBeLessThanOrEqual(1024)
    expect(grid.cellSizeM).toBeGreaterThan(1)
    expect(grid.extent.maxXM).toBeGreaterThanOrEqual(5000)
    expect(grid.extent.maxYM).toBeGreaterThanOrEqual(5000)
  })
})

/**
 * A single-axis tracker's module plane stands above its rotation axis along the plane's normal, so
 * it turns with the panels. The dimensions on the side views in Arctech's SkyLine II and SkySmart
 * II datasheets work out to 0.102 m for one module high and 0.195 m for two high, and the planner
 * reads 0.1 m and 0.2 m where an array stores no height. `crates/agv-sim/tests/geometry_spec.rs`
 * holds the Rust's twin of each of these tests, on this file's array
 */
describe("the module plane above a single-axis tracker's axis", () => {
  // clear of both defaults, so a default can't pass for it
  const HEIGHT_M = 0.3
  const stored = (planeM: number | undefined): { readonly panelsAboveAxisM?: Meters } =>
    planeM === undefined ? {} : { panelsAboveAxisM: planeM as Meters }

  interface Kind {
    readonly label: string
    readonly axisAzimuthDeg: number
    /** The array with its module plane at a stored height, or by its module stack with none */
    readonly build: (planeM?: number) => PvArray
  }
  // every tracker tracks all day and never backtracks, so a low sun turns it to its stop each way
  const KINDS: readonly Kind[] = [
    {
      label: 'a level axis',
      axisAzimuthDeg: 180,
      build: (planeM) =>
        rawArray(
          {},
          {
            mode: 'single-axis-horizontal-ns',
            axisTiltDeg: 0 as Degrees,
            axisAzimuthDeg: 180 as Degrees,
            maxRotationDeg: 60 as Degrees,
            backtracking: false,
            ...stored(planeM),
          },
        ),
    },
    {
      label: 'a crop-favoring axis',
      axisAzimuthDeg: 180,
      build: (planeM) =>
        rawArray(
          {},
          {
            mode: 'single-axis-crop-favoring',
            axisTiltDeg: 0 as Degrees,
            axisAzimuthDeg: 180 as Degrees,
            maxRotationDeg: 60 as Degrees,
            backtracking: false,
            trackFromSolarHour: 0,
            trackUntilSolarHour: 24,
            ...stored(planeM),
          },
        ),
    },
    {
      label: 'a sloped axis',
      axisAzimuthDeg: 90,
      build: (planeM) =>
        rawArray(
          { rowAzimuthDeg: 90 as Degrees },
          {
            mode: 'single-axis-tilted',
            axisTiltDeg: 20 as Degrees,
            axisAzimuthDeg: 90 as Degrees,
            maxRotationDeg: 60 as Degrees,
            backtracking: false,
            ...stored(planeM),
          },
        ),
    },
  ]

  /** At rest, at the stop each way, and at turns between, as (sun elevation, sun azimuth) */
  const posesOf = (axisAzimuthDeg: number): readonly (readonly [number, number])[] => [
    [-90, 0],
    [5, axisAzimuthDeg + 90],
    [5, axisAzimuthDeg - 90],
    [30, axisAzimuthDeg + 60],
    [50, axisAzimuthDeg - 150],
    [20, axisAzimuthDeg + 20],
  ]
  const posed = (array: PvArray, elevationDeg: number, azimuthDeg: number) =>
    panelSnapshot(
      [array],
      0 as EpochMillis,
      elevationDeg as Degrees,
      azimuthDeg as Degrees,
      NO_SITE_LATITUDE_DEG,
    ).panels
  const heightsOf = (array: PvArray, axisAzimuthDeg: number): readonly number[] =>
    posesOf(axisAzimuthDeg).flatMap(([elevation, azimuth]) =>
      posed(array, elevation, azimuth).flatMap((panel) =>
        panel.corners.vertices.map((vertex) => vertex.zM),
      ),
    )

  it('reads the default for its module stack where nothing is stored, and the stored height over it', () => {
    expect(PANELS_ABOVE_AXIS_ONE_HIGH_M).toBe(0.1)
    expect(PANELS_ABOVE_AXIS_STACKED_M).toBe(0.2)
    for (const { label, build } of KINDS) {
      // a 2 m collector over modules 2, 1.4, 1.3, 1 and 0.7 m high stacks one, one, two, two and
      // three high, and the default is 0.1 m for one and 0.2 m for two or more
      for (const [moduleHeightM, stack, want] of [
        [2, 1, 0.1],
        [1.4, 1, 0.1],
        [1.3, 2, 0.2],
        [1, 2, 0.2],
        [0.7, 3, 0.2],
      ] as const) {
        const array = rawArray({}, build().tracker, {
          ...defaultModule,
          heightM: moduleHeightM as Meters,
        })
        expect(moduleStackCount(array), `${label}, ${moduleHeightM} m modules`).toBe(stack)
        expect(panelsAboveAxisM(array), `${label}, ${moduleHeightM} m modules`).toBe(want)
      }
      // a stored height wins, and a stored 0 is a height
      for (const planeM of [0.35, 0, 1.2]) {
        expect(panelsAboveAxisM(build(planeM)), label).toBe(planeM)
      }
    }
    // a fixed row has no axis and a dual-axis column turns about its own center
    for (const tracker of [
      { mode: 'fixed', tiltDeg: 30 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
      { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
    ] as const) {
      expect(panelsAboveAxisM(rawArray({}, tracker)), tracker.mode).toBe(0)
    }
  })

  it('poses an array that stores nothing where the default for its stack puts it', () => {
    for (const { label, axisAzimuthDeg, build } of KINDS) {
      // this file's array is one module high, so the default is the one-high figure. Two modules
      // high, the stacked one
      const oneHigh = build()
      const twoHigh = rawArray(oneHigh.geometry, oneHigh.tracker, {
        ...defaultModule,
        heightM: 1 as Meters,
      })
      for (const [array, planeM] of [
        [oneHigh, PANELS_ABOVE_AXIS_ONE_HIGH_M],
        [twoHigh, PANELS_ABOVE_AXIS_STACKED_M],
      ] as const) {
        const explicit = { ...array, tracker: { ...array.tracker, ...stored(planeM) } }
        for (const [elevation, azimuth] of posesOf(axisAzimuthDeg)) {
          expect(posed(array, elevation, azimuth), `${label}, ${planeM} m`).toEqual(
            posed(explicit as PvArray, elevation, azimuth),
          )
        }
      }
    }
  })

  it("moves every corner of every panel by the height along the panel's own normal, whatever the turn", () => {
    let compared = 0
    let turned = 0
    for (const { label, axisAzimuthDeg, build } of KINDS) {
      const onAxis = build(0)
      const lifted = build(HEIGHT_M)
      for (const [elevation, azimuth] of posesOf(axisAzimuthDeg)) {
        const before = posed(onAxis, elevation, azimuth)
        const after = posed(lifted, elevation, azimuth)
        expect(after).toHaveLength(before.length)
        after.forEach((panel, index) => {
          const was = before[index]
          if (was === undefined) throw new Error('a panel is missing')
          // the pose is the same, and the plane's own normal, read off its corners, is the pose's
          expect(panel.normal).toEqual(was.normal)
          expect(panel.tiltDeg).toBe(was.tiltDeg)
          expect(panel.surfaceAzimuthDeg).toBe(was.surfaceAzimuthDeg)
          const geometric = planeNormal(panel.corners.vertices)
          const along = [panel.normal.x, panel.normal.y, panel.normal.z]
          const dot = geometric.reduce((sum, c, axis) => sum + c * (along[axis] ?? 0), 0)
          expect(Math.abs(dot), label).toBeCloseTo(1, 12)
          panel.corners.vertices.forEach((vertex, corner) => {
            const origin = was.corners.vertices[corner]
            if (origin === undefined) throw new Error('a corner is missing')
            expect(vertex.xM - origin.xM, `${label} x`).toBeCloseTo(HEIGHT_M * panel.normal.x, 12)
            expect(vertex.yM - origin.yM, `${label} y`).toBeCloseTo(HEIGHT_M * panel.normal.y, 12)
            expect(vertex.zM - origin.zM, `${label} z`).toBeCloseTo(HEIGHT_M * panel.normal.z, 12)
          })
          compared += 1
          if (panel.tiltDeg > 1) turned += 1
        })
      }
    }
    // 3 rows of 2 panels, 6 poses and 3 kinds, and the turned poses are most of them
    expect(compared).toBe(3 * 6 * 6)
    expect(turned).toBeGreaterThan(50)
  })

  it('stands the middle of the plane the height above the axis, up by its cosine and to the face by its sine', () => {
    // a level row at the 60 degree stop: the normal is (sin 60, 0, cos 60) toward the face
    const level = KINDS[0]?.build(HEIGHT_M)
    if (level === undefined) throw new Error('no level array')
    const [panel] = posed(level, 5, 270)
    if (panel === undefined) throw new Error('no panel')
    const mean = (pick: (v: { readonly xM: number; readonly zM: number }) => number) =>
      panel.corners.vertices.reduce((sum, v) => sum + pick(v), 0) / 4
    // rows run along 180 and the three stand 5 m apart, the first 5 m to the east. A low sun in the
    // west faces the panel 270, so its face looks west and the plane moves that way
    expect(panel.surfaceAzimuthDeg).toBeCloseTo(270, 12)
    expect(mean((v) => v.zM)).toBeCloseTo(3 + HEIGHT_M * Math.cos(60 * DEG_TO_RAD), 12)
    expect(mean((v) => v.xM)).toBeCloseTo(5 - HEIGHT_M * Math.sin(60 * DEG_TO_RAD), 12)
  })

  it('derives the reach, the floor and the height from the plane where it stands, at rest and at the stop each way', () => {
    for (const { label, axisAzimuthDeg, build } of KINDS) {
      for (const planeM of [0, 0.1, 0.2, HEIGHT_M, 0.45]) {
        const array = build(planeM)
        const heights = heightsOf(array, axisAzimuthDeg)
        const lowest = Math.min(...heights)
        const highest = Math.max(...heights)
        const where = `${label}, ${planeM} m`
        expect(edgeReachM(array).lowerM, where).toBeCloseTo(lowest, 12)
        expect(edgeReachM(array).upperM, where).toBeCloseTo(highest, 12)
        expect(derivedArrayMetrics(array).maxHeightM, where).toBeCloseTo(highest, 12)
        // the axis has to stand as high as the plane's lowest edge dips below the axis, and never
        // below the ground
        expect(minClearanceHeightM(array), where).toBeCloseTo(
          Math.max(0, array.geometry.clearanceHeightM - lowest),
          12,
        )
        // and the heights at a turn are the quads' own, edge by edge
        for (const tilt of [0, 30, 60]) {
          const slope = isSingleAxisTracker(array.tracker)
            ? cosDeg(slopedAxisOf(array.tracker)?.axisTiltDeg ?? 0)
            : 1
          const lift = planeM * cosDeg(tilt) * slope
          const rise = (2 / 2) * sinDeg(tilt) * slope
          expect(edgeHeightsM(array, tilt as Degrees).lowerM, `${where}, tilt ${tilt}`).toBeCloseTo(
            3 - rise + lift,
            12,
          )
          expect(edgeHeightsM(array, tilt as Degrees).upperM, `${where}, tilt ${tilt}`).toBeCloseTo(
            3 + rise + lift,
            12,
          )
          // about the axis, which the tube and the posts stand on, the plane's height isn't there
          const about = edgeHeightsAboutAxisM(array, tilt as Degrees)
          expect(about.lowerM, `${where}, tilt ${tilt}, about the axis`).toBeCloseTo(3 - rise, 12)
          expect(about.upperM, `${where}, tilt ${tilt}, about the axis`).toBeCloseTo(3 + rise, 12)
        }
      }
    }
    // the closed forms on the level axis: half the 2 m collector times sin 60 either side of the 3 m
    // axis, and the plane's own lift of its height times cos 60 on top of both
    const level = KINDS[0]?.build(HEIGHT_M)
    if (level === undefined) throw new Error('no level array')
    const halfRise = Math.sin(60 * DEG_TO_RAD)
    const lift = HEIGHT_M * Math.cos(60 * DEG_TO_RAD)
    expect(edgeReachM(level).lowerM).toBeCloseTo(3 - halfRise + lift, 12)
    expect(edgeReachM(level).upperM).toBeCloseTo(3 + halfRise + lift, 12)
    expect(minClearanceHeightM(level)).toBeCloseTo(halfRise - lift, 12)
  })

  it('keeps the axis at or above the ground where the plane lifts the lowest edge clear of it', () => {
    // a tracker with no turn to speak of: the plane stands the height above an axis at the ground
    const array = rawArray(
      {},
      {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: 0 as Degrees,
        axisAzimuthDeg: 180 as Degrees,
        maxRotationDeg: 0 as Degrees,
        backtracking: false,
        panelsAboveAxisM: HEIGHT_M as Meters,
      },
    )
    expect(edgeReachM(array).lowerM).toBeCloseTo(3 + HEIGHT_M, 12)
    expect(minClearanceHeightM(array)).toBe(0)
  })

  it('leaves the rotation, the pose and backtracking as they are', () => {
    const backtracking = (planeM: number) =>
      rawArray(
        { pitchM: 3 as Meters },
        {
          mode: 'single-axis-horizontal-ns',
          axisTiltDeg: 0 as Degrees,
          axisAzimuthDeg: 180 as Degrees,
          maxRotationDeg: 60 as Degrees,
          backtracking: true,
          panelsAboveAxisM: planeM as Meters,
        },
      )
    let checked = 0
    for (const build of [...KINDS.map((kind) => kind.build), backtracking]) {
      for (const [elevation, azimuth] of [
        [5, 90],
        [20, 130],
        [45, 180],
        [30, 250],
        [8, 275],
      ] as const) {
        const [on, off] = [build(0), build(HEIGHT_M)]
        const args = [elevation as Degrees, azimuth as Degrees, NO_SITE_LATITUDE_DEG] as const
        expect(trackerRotationDeg(off, ...args)).toBe(trackerRotationDeg(on, ...args))
        expect(surfaceOrientation(off, ...args)).toEqual(surfaceOrientation(on, ...args))
        checked += 1
      }
    }
    expect(checked).toBe(4 * 5)
  })
})
