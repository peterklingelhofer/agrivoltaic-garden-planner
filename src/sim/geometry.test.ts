import { describe, expect, it } from 'bun:test'
import type { Extent2D } from '../types/geo'
import { arrayId } from '../types/ids'
import type {
  DerivedArrayMetrics,
  ModuleSpec,
  PvArray,
  RowGeometry,
  TrackerConfig,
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
  edgeReachM,
  gridForExtent,
  groundCoverRatio,
  minClearanceHeightM,
  minimumPitchM,
  panelSnapshot,
  projectedGroundCoverRatio,
  sceneExtent,
  solarTimeHours,
  surfaceOrientation,
  trackerRotationDeg,
} from './geometry'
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
 * ideal rotation passes 90 degrees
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
