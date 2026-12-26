import { beforeEach, describe, expect, it } from 'bun:test'
import { viridis } from './colormap'
import { DEFAULT_ROW_GEOMETRY, makeArray } from './defaults'
import { arrayLayout, panelOrientation } from './derive'
import {
  polygonAreaM2,
  polygonOf,
  pointInPolygon,
  rectangleOf,
  rectangleRing,
  ringAreaM2,
  toSceneXZ,
  vec2,
} from './geom'
import { overlayField } from './overlay'
import { resetAppStore, useAppStore } from './store'
import { sunVector } from './sun'
import {
  derivedArrayMetrics,
  panelsAboveAxisM,
  panelSnapshot,
  surfaceOrientation,
  trackerRotationDeg,
} from '../sim/geometry'
import {
  isSingleAxisTracker,
  type PvArray,
  type SingleAxisTracking,
  type TrackerConfig,
} from '../types/pv'
import { degrees, degreesLatitude, type EpochMillis, meters } from '../types/units'

/** Every array here is fixed or on a horizontal single axis, and neither pose reads the latitude */
const NO_SITE_LATITUDE_DEG = degreesLatitude(0)

beforeEach(() => resetAppStore())

describe('geometry helpers', () => {
  it('measures polygon area and containment', () => {
    const polygon = polygonOf(rectangleRing(vec2(0, 0), 4, 2))
    expect(polygonAreaM2(polygon)).toBeCloseTo(8, 6)
    expect(pointInPolygon(polygon, 0, 0)).toBe(true)
    expect(pointInPolygon(polygon, 9, 0)).toBe(false)
  })

  /**
   * The question anyone resizing a boundary by two numbers has to ask first, so it's answered
   * conservatively: everything a width and a depth wouldn't put back is refused
   */
  it('reads back the rectangle it wrote, and refuses every other shape', () => {
    const measured = rectangleOf(rectangleRing(vec2(2, -1), 8, 6))
    expect(measured?.widthM).toBeCloseTo(8, 6)
    expect(measured?.depthM).toBeCloseTo(6, 6)
    expect(measured?.center.xM).toBeCloseTo(2, 6)
    expect(measured?.center.yM).toBeCloseTo(-1, 6)

    // a rotated rectangle is a shape two numbers can't put back where its corners were
    expect(rectangleOf(rectangleRing(vec2(0, 0), 8, 6, 30))).toBeNull()
    // an L drawn by hand, a triangle, and a ring that crosses itself inside its own box
    expect(
      rectangleOf([vec2(0, 0), vec2(4, 0), vec2(4, 2), vec2(2, 2), vec2(2, 4), vec2(0, 4)]),
    ).toBeNull()
    expect(rectangleOf([vec2(0, 0), vec2(4, 0), vec2(0, 4)])).toBeNull()
    expect(rectangleOf([vec2(0, 0), vec2(4, 4), vec2(4, 0), vec2(0, 4)])).toBeNull()
  })

  it('maps site north onto scene -z', () => {
    const [x, z] = toSceneXZ(vec2(3, 5))
    expect(x).toBeCloseTo(3, 6)
    expect(z).toBeCloseTo(-5, 6)
  })
})

describe('sun vector', () => {
  it('points south at solar noon in the northern hemisphere', () => {
    const [x, y, z] = sunVector(45, 180)
    expect(x).toBeCloseTo(0, 6)
    expect(y).toBeCloseTo(Math.SQRT1_2, 6)
    expect(z).toBeCloseTo(Math.SQRT1_2, 6)
  })

  it('points east at sunrise', () => {
    const [x, y, z] = sunVector(0, 90)
    expect(x).toBeCloseTo(1, 6)
    expect(y).toBeCloseTo(0, 6)
    expect(z).toBeCloseTo(0, 6)
  })
})

describe('array metrics', () => {
  it('derives GCR from collector width over pitch', () => {
    const array = makeArray(1)
    const metrics = derivedArrayMetrics(array)
    expect(metrics.groundCoverRatio).toBeCloseTo(
      array.geometry.collectorWidthM / array.geometry.pitchM,
      6,
    )
    expect(metrics.projectedGroundCoverRatio).toBeLessThanOrEqual(metrics.groundCoverRatio)
    expect(metrics.maxHeightM).toBeGreaterThan(array.geometry.clearanceHeightM)
  })

  it('hangs a tracker from its axis at the clearance height', () => {
    // the module plane stands on the axis here: the panels above it have a test of their own below
    const array = makeArray(1, {
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(55),
        backtracking: true,
        panelsAboveAxisM: meters(0),
      },
    })
    const { clearanceHeightM, collectorWidthM } = array.geometry
    expect(derivedArrayMetrics(array).maxHeightM).toBeCloseTo(
      clearanceHeightM + (collectorWidthM / 2) * Math.sin((55 * Math.PI) / 180),
      9,
    )
    const { torqueTubes } = arrayLayout(array, 20, 90, NO_SITE_LATITUDE_DEG)
    for (const tube of torqueTubes) expect(tube[1]).toBeCloseTo(clearanceHeightM, 9)
  })

  it('keeps a tracker off the ground and its rows apart, and leaves a fixed row alone', () => {
    const tracker = makeArray(1, {
      geometry: { ...DEFAULT_ROW_GEOMETRY, clearanceHeightM: meters(0.5), pitchM: meters(1) },
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(55),
        backtracking: true,
        panelsAboveAxisM: meters(0),
      },
    })
    const { clearanceHeightM, collectorWidthM, pitchM } = tracker.geometry
    // the axis stands as high as the lower edge dips at the stop, and the rows pass through flat
    expect(clearanceHeightM).toBeCloseTo((collectorWidthM / 2) * Math.sin((55 * Math.PI) / 180), 9)
    expect(pitchM).toBe(collectorWidthM)

    const fixed = makeArray(1, {
      geometry: { ...DEFAULT_ROW_GEOMETRY, clearanceHeightM: meters(0), pitchM: meters(1) },
    })
    expect(fixed.geometry.clearanceHeightM).toBe(0)
    expect(fixed.geometry.pitchM).toBe(1)
  })

  it('lays out one module per row, column and stack level', () => {
    const array = makeArray(1)
    const layout = arrayLayout(array, 45, 180, NO_SITE_LATITUDE_DEG)
    expect(layout.modules.length).toBe(
      array.geometry.rowCount * array.geometry.modulesPerRow * layout.stackCount,
    )
    expect(layout.torqueTubes.length).toBe(array.geometry.rowCount)
    expect(layout.orientation.surfaceAzimuthDeg).toBeCloseTo(180, 6)
  })

  it('spaces rows by the pitch across the row axis', () => {
    const array = makeArray(1)
    const layout = arrayLayout(
      { ...array, geometry: { ...array.geometry, rowAzimuthDeg: degrees(90) } },
      45,
      180,
      NO_SITE_LATITUDE_DEG,
    )
    const first = layout.torqueTubes[0]
    const second = layout.torqueTubes[1]
    expect(first).toBeDefined()
    expect(second).toBeDefined()
    expect(
      Math.hypot((second?.[0] ?? 0) - (first?.[0] ?? 0), (second?.[2] ?? 0) - (first?.[2] ?? 0)),
    ).toBeCloseTo(array.geometry.pitchM, 6)
  })

  it('stands every post from the ground up to the torque tube', () => {
    const array = makeArray(1, {
      tracker: { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(180) },
    })
    const { posts, postHeightM, torqueTubes } = arrayLayout(array, 45, 180, NO_SITE_LATITUDE_DEG)
    const tubeHeight = torqueTubes[0]?.[1] ?? Number.NaN
    expect(posts.length).toBeGreaterThan(0)
    // a post is centered halfway up, so it only reaches the tube at the tube's full height
    for (const post of posts) {
      expect(post[1] - postHeightM / 2).toBeCloseTo(0, 9)
      expect(post[1] + postHeightM / 2).toBeCloseTo(tubeHeight, 9)
    }
  })
})

/**
 * The scene reads the pose the bake and the energy chain read, so a row is drawn standing where its
 * light was computed. The fixed, level single-axis and crop-favoring rows are drawn as they always
 * were, which is the tilt, the azimuth a quarter turn off the axis, and the rotation
 */
describe('panelOrientation', () => {
  const trackers: readonly (readonly [string, TrackerConfig])[] = [
    ['fixed', { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(195) }],
    [
      'level',
      {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(55),
        backtracking: true,
      },
    ],
    [
      'level, axis the other way',
      {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(20),
        maxRotationDeg: degrees(60),
        backtracking: false,
      },
    ],
    [
      'crop-favoring',
      {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(160),
        maxRotationDeg: degrees(60),
        backtracking: true,
        trackFromSolarHour: 11,
        trackUntilSolarHour: 15,
      },
    ],
  ]
  const suns = [
    [5, 80],
    [20, 110],
    [45, 150],
    [62, 180],
    [40, 220],
    [12, 285],
    [70, 10],
    [-10, 0],
  ] as const

  it('draws the fixed, level and crop-favoring rows as the scene always did', () => {
    let compared = 0
    for (const [label, tracker] of trackers) {
      const array = makeArray(1, { tracker })
      for (const [elevation, azimuth] of suns) {
        const rotation = trackerRotationDeg(
          array,
          degrees(elevation),
          degrees(azimuth),
          degreesLatitude(40),
        ) as number
        if (!isSingleAxisTracker(tracker) && tracker.mode !== 'fixed') throw new Error(label)
        const was =
          tracker.mode === 'fixed'
            ? {
                tiltDeg: tracker.tiltDeg as number,
                surfaceAzimuthDeg: tracker.surfaceAzimuthDeg as number,
                rotationDeg: tracker.tiltDeg as number,
              }
            : {
                tiltDeg: Math.abs(rotation),
                surfaceAzimuthDeg: (tracker.axisAzimuthDeg as number) + (rotation >= 0 ? 90 : -90),
                rotationDeg: rotation,
              }
        const now = panelOrientation(array, elevation, azimuth, 40)
        expect(now.tiltDeg, label).toBeCloseTo(was.tiltDeg, 12)
        expect(now.rotationDeg, label).toBeCloseTo(was.rotationDeg, 12)
        // the same direction, written in 0 to 360
        const off =
          ((((now.surfaceAzimuthDeg - was.surfaceAzimuthDeg + 180) % 360) + 360) % 360) - 180
        expect(Math.abs(off), label).toBeLessThan(1e-9)
        compared += 1
      }
    }
    expect(compared).toBe(trackers.length * suns.length)
  })

  it('is the pose the bake poses the panels in, for every mode', () => {
    const everyMode: readonly TrackerConfig[] = [
      ...trackers.map(([, tracker]) => tracker),
      {
        mode: 'single-axis-tilted',
        axisTiltDeg: degrees(20),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(60),
        backtracking: true,
      },
      { mode: 'dual-axis', maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    ]
    for (const tracker of everyMode) {
      const array = makeArray(1, { tracker })
      for (const [elevation, azimuth] of suns) {
        const drawn = panelOrientation(array, elevation, azimuth, 40)
        const posed = surfaceOrientation(
          array,
          degrees(elevation),
          degrees(azimuth),
          degreesLatitude(40),
        )
        expect(drawn).toEqual({
          tiltDeg: posed.tiltDeg,
          surfaceAzimuthDeg: posed.surfaceAzimuthDeg,
          rotationDeg: posed.rotationDeg,
        })
      }
    }
  })

  it('turns a dual-axis panel to the sun while it tracks, and lays it level, square to its rows, below its lowest elevation', () => {
    const array = makeArray(1, {
      tracker: { mode: 'dual-axis', maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    })
    const tracking = panelOrientation(array, 35, 250, 40)
    expect(tracking.tiltDeg).toBeCloseTo(55, 12)
    expect(tracking.surfaceAzimuthDeg).toBeCloseTo(250, 12)
    const resting = panelOrientation(array, 3, 80, 40)
    expect(resting.tiltDeg).toBe(0)
    // the default rows run along 90, so a level panel faces 180
    expect(resting.surfaceAzimuthDeg).toBeCloseTo(180, 12)
  })
})

/**
 * A row on a sloped axis is drawn along its axis, in the frame the bake poses it in: the modules lie
 * end to end on the axis, the tube lies along it, and each post stands from the ground to the axis
 * where it stands
 */
describe('arrayLayout on a sloped axis', () => {
  const axisAzimuthDeg = 90
  // the module plane stands on the axis in these, which is the pose the tests below describe. The
  // panels above the axis have a describe of their own after them
  const tilted = makeArray(1, {
    geometry: { ...DEFAULT_ROW_GEOMETRY, rowCount: 2, rowAzimuthDeg: degrees(axisAzimuthDeg) },
    tracker: {
      mode: 'single-axis-tilted',
      axisTiltDeg: degrees(20),
      axisAzimuthDeg: degrees(axisAzimuthDeg),
      maxRotationDeg: degrees(55),
      backtracking: false,
      panelsAboveAxisM: meters(0),
    },
  })
  const { clearanceHeightM, rowLengthM, pitchM } = tilted.geometry
  const sin20 = Math.sin((20 * Math.PI) / 180)
  const cos20 = Math.cos((20 * Math.PI) / 180)
  // the row is its twelve default modules long, 1.134 m each
  const spanM = rowLengthM
  const middleM = clearanceHeightM + (spanM / 2) * sin20

  it('stands the tube at the middle of the axis and each post up to the axis where it stands', () => {
    // the sun in the east and low, so the row is turned to its stop
    const layout = arrayLayout(tilted, 5, 90, NO_SITE_LATITUDE_DEG)
    expect(layout.slopedAxis).toEqual({ tiltDeg: 20, azimuthDeg: 90 })
    expect(layout.torqueTubes).toHaveLength(2)
    for (const tube of layout.torqueTubes) expect(tube[1]).toBeCloseTo(middleM, 9)
    expect(layout.posts.length).toBe(layout.postHeightsM.length)
    expect(layout.posts.length).toBeGreaterThan(2)
    layout.posts.forEach((post, index) => {
      const height = layout.postHeightsM[index] ?? Number.NaN
      // a post is centered halfway up, so its top is the axis at that post
      expect(post[1]).toBeCloseTo(height / 2, 9)
      // the tube's distance from its middle, along the east-west axis, which the posts stand under
      const row = Math.round(index / (layout.posts.length / 2) - 0.5)
      const tube = layout.torqueTubes[row] ?? [0, 0, 0]
      const along = (post[0] - tube[0]) / cos20
      expect(height).toBeCloseTo(middleM - along * sin20, 9)
      expect(post[2]).toBeCloseTo(tube[2], 9)
    })
    // the high end stands the climb above the low end, which stands at the clearance
    const heights = layout.postHeightsM.slice(0, layout.postHeightsM.length / 2)
    expect(Math.max(...heights)).toBeCloseTo(clearanceHeightM + spanM * sin20, 9)
    expect(Math.min(...heights)).toBeCloseTo(clearanceHeightM, 9)
    expect(layout.postHeightM).toBeCloseTo(clearanceHeightM + spanM * sin20, 9)
  })

  it('lays the modules end to end along the axis, descending toward its azimuth', () => {
    const layout = arrayLayout(tilted, -10, 0, NO_SITE_LATITUDE_DEG)
    // at rest the slope is the axis itself, and the collector stack is level across it
    const stack = layout.stackCount
    const firstRow = layout.modules.filter((m) => m.rowIndex === 0)
    const columns = [...new Set(firstRow.map((m) => m.columnIndex))].sort((a, b) => a - b)
    expect(columns).toHaveLength(12)
    const step = spanM / 12
    const tube = layout.torqueTubes[0] ?? [0, 0, 0]
    columns.forEach((column) => {
      const along = (column - 5.5) * step
      const across = firstRow.filter((m) => m.columnIndex === column)
      expect(across).toHaveLength(stack)
      for (const module of across) {
        // east is the axis azimuth 90, so the axis runs along +x and descends toward it
        expect(module.position[1]).toBeCloseTo(middleM - along * sin20, 9)
        expect(module.position[0] - tube[0]).toBeCloseTo(along * cos20, 9)
      }
    })
    const east = firstRow.find((m) => m.columnIndex === 11)
    const west = firstRow.find((m) => m.columnIndex === 0)
    expect((east?.position[1] ?? 0) < (west?.position[1] ?? 0)).toBe(true)
  })

  /**
   * The picture and the bake pose one axis, which climbs over the row's whole length, and the row is
   * as long as its panels
   */
  it('stands on the axis the bake poses, however many panels the row holds', () => {
    type Vec3 = readonly [number, number, number]
    const mean = (points: readonly Vec3[]): Vec3 => [
      points.reduce((sum, p) => sum + p[0], 0) / points.length,
      points.reduce((sum, p) => sum + p[1], 0) / points.length,
      points.reduce((sum, p) => sum + p[2], 0) / points.length,
    ]
    // the scene's east, up and south are the bake's east, up and north reversed
    const inBake = (p: Vec3): Vec3 => [p[0], -p[2], p[1]]
    for (const modulesPerRow of [6, 12, 20]) {
      for (const axisTiltDeg of [20, -15]) {
        const label = `${modulesPerRow} modules, axis tilt ${axisTiltDeg}`
        const array = makeArray(1, {
          geometry: { ...tilted.geometry, rowCount: 1, modulesPerRow },
          tracker: {
            mode: 'single-axis-tilted',
            axisTiltDeg: degrees(axisTiltDeg),
            axisAzimuthDeg: degrees(axisAzimuthDeg),
            maxRotationDeg: degrees(55),
            backtracking: false,
            panelsAboveAxisM: meters(0),
          },
        })
        const layout = arrayLayout(array, 30, 150, NO_SITE_LATITUDE_DEG)
        // each baked module's middle is on the axis, which is the mean of its four corners, and the
        // axis runs through them end to end
        const middles = panelSnapshot(
          [array],
          0 as EpochMillis,
          degrees(30),
          degrees(150),
          NO_SITE_LATITUDE_DEG,
        ).panels.map((panel): Vec3 => {
          return mean(panel.corners.vertices.map((c): Vec3 => [c.xM, c.yM, c.zM]))
        })
        const [first, last] = [middles[0], middles[middles.length - 1]]
        if (first === undefined || last === undefined) throw new Error('the array has no module')
        const origin = mean(middles)
        const length = Math.hypot(last[0] - first[0], last[1] - first[1], last[2] - first[2])
        const dir: Vec3 = [
          (last[0] - first[0]) / length,
          (last[1] - first[1]) / length,
          (last[2] - first[2]) / length,
        ]
        // the picture's point must stand where the bake's axis does, at the same height
        const onBakedAxis = (point: Vec3, what: string) => {
          const q = inBake(point)
          const s =
            (q[0] - origin[0]) * dir[0] + (q[1] - origin[1]) * dir[1] + (q[2] - origin[2]) * dir[2]
          expect(q[2], `${label}, ${what}'s height`).toBeCloseTo(origin[2] + dir[2] * s, 9)
          expect(
            Math.hypot(q[0] - origin[0] - dir[0] * s, q[1] - origin[1] - dir[1] * s),
            `${label}, ${what} off the axis`,
          ).toBeLessThan(1e-9)
        }

        // a column's stack is centered on the axis, so the mean of its modules is the axis there
        const columns = new Map<number, Vec3[]>()
        for (const module of layout.modules) {
          columns.set(module.columnIndex, [
            ...(columns.get(module.columnIndex) ?? []),
            module.position,
          ])
        }
        expect(columns.size, label).toBe(modulesPerRow)
        for (const stack of columns.values()) onBakedAxis(mean(stack), 'module')
        const [tube] = layout.torqueTubes
        if (tube === undefined) throw new Error('the array has no torque tube')
        onBakedAxis(tube, 'tube')
        layout.posts.forEach((post, index) => {
          onBakedAxis([post[0], layout.postHeightsM[index] ?? Number.NaN, post[2]], 'post')
        })
        // the row's low end stands at the clearance, as the bake's does
        const climbM = array.geometry.rowLengthM * Math.abs(Math.sin((axisTiltDeg * Math.PI) / 180))
        expect(tube[1] - climbM / 2, label).toBeCloseTo(clearanceHeightM, 9)
      }
    }
  })

  it('stacks the modules of a column up the slope, the first at its upper edge, whichever way the row is turned', () => {
    // a low sun across the axis either side turns the row to its stop each way
    for (const azimuth of [0, 180]) {
      const layout = arrayLayout(tilted, 5, azimuth, NO_SITE_LATITUDE_DEG)
      expect(layout.stackCount).toBe(2)
      expect(Math.abs(layout.orientation.rotationDeg)).toBeCloseTo(55, 9)
      const column = layout.modules.filter((m) => m.rowIndex === 0 && m.columnIndex === 5)
      const upper = column.find((m) => m.stackIndex === 0)
      const lower = column.find((m) => m.stackIndex === 1)
      expect((upper?.position[1] ?? 0) > (lower?.position[1] ?? 0)).toBe(true)
    }
  })

  it('draws the collector as the quad the pose puts it in, a span long and a collector wide', () => {
    type Vec3 = readonly [number, number, number]
    const sub = (p: Vec3, q: Vec3): Vec3 => [p[0] - q[0], p[1] - q[1], p[2] - q[2]]
    const dot = (p: Vec3, q: Vec3): number => p[0] * q[0] + p[1] * q[1] + p[2] * q[2]
    const cross = (p: Vec3, q: Vec3): Vec3 => [
      p[1] * q[2] - p[2] * q[1],
      p[2] * q[0] - p[0] * q[2],
      p[0] * q[1] - p[1] * q[0],
    ]
    for (const [elevation, azimuth] of [
      [5, 90],
      [30, 150],
      [60, 180],
      [20, 270],
    ] as const) {
      const layout = arrayLayout(tilted, elevation, azimuth, NO_SITE_LATITUDE_DEG)
      const quad = layout.collectors[0]
      if (quad === undefined) throw new Error('the array has no collector')
      const [a, b, c] = quad
      const alongEdge = sub(b, a)
      const slopeEdge = sub(c, b)
      expect(Math.hypot(...alongEdge)).toBeCloseTo(spanM, 9)
      expect(Math.hypot(...slopeEdge)).toBeCloseTo(3.524, 9)
      expect(Math.abs(dot(alongEdge, slopeEdge))).toBeLessThan(1e-9)
      // the plane's normal is the pose's, in scene coordinates, which are east, up and south
      const normal = cross(alongEdge, slopeEdge)
      const { tiltDeg, surfaceAzimuthDeg } = layout.orientation
      const tilt = (tiltDeg * Math.PI) / 180
      const facing = (surfaceAzimuthDeg * Math.PI) / 180
      const want: Vec3 = [
        Math.sin(facing) * Math.sin(tilt),
        Math.cos(tilt),
        -Math.cos(facing) * Math.sin(tilt),
      ]
      expect(Math.abs(dot(normal, want)) / Math.hypot(...normal)).toBeCloseTo(1, 9)
    }
  })

  it('steps the rows one pitch apart across the axis', () => {
    const layout = arrayLayout(tilted, 40, 150, NO_SITE_LATITUDE_DEG)
    const [first, second] = layout.torqueTubes
    expect(
      Math.hypot((second?.[0] ?? 0) - (first?.[0] ?? 0), (second?.[2] ?? 0) - (first?.[2] ?? 0)),
    ).toBeCloseTo(pitchM, 9)
    expect(second?.[1]).toBeCloseTo(first?.[1] ?? Number.NaN, 12)
  })

  it('leaves a level axis a level axis, its posts all the one height', () => {
    const level = makeArray(1, {
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: true,
      },
    })
    const layout = arrayLayout(level, 40, 150, NO_SITE_LATITUDE_DEG)
    expect(layout.slopedAxis).toBeNull()
    expect(layout.postHeightsM.length).toBe(layout.posts.length)
    for (const height of layout.postHeightsM) expect(height).toBe(layout.postHeightM)
  })
})

/**
 * A tracker's module plane stands above its axis along its normal, and the picture draws each module
 * where the bake poses it: the tube and the posts stay on the axis, and the modules and the surface
 * they tile stand off it. Tested as the sloped axis above is, with the drawn modules against the
 * baked quads
 */
describe('arrayLayout with the panels above the axis', () => {
  type Vec3 = readonly [number, number, number]
  const mean = (points: readonly Vec3[]): Vec3 => [
    points.reduce((sum, p) => sum + p[0], 0) / points.length,
    points.reduce((sum, p) => sum + p[1], 0) / points.length,
    points.reduce((sum, p) => sum + p[2], 0) / points.length,
  ]
  // the scene's east, up and south are the bake's east, up and north reversed
  const inBake = (p: Vec3): Vec3 => [p[0], -p[2], p[1]]
  const geometry = { ...DEFAULT_ROW_GEOMETRY, rowCount: 1, rowAzimuthDeg: degrees(90) }
  const stored = (
    planeM: number | undefined,
  ): { readonly panelsAboveAxisM?: ReturnType<typeof meters> } =>
    planeM === undefined ? {} : { panelsAboveAxisM: meters(planeM) }
  const trackers = (planeM: number | undefined): readonly (readonly [string, TrackerConfig])[] => [
    [
      'a level axis',
      {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: false,
        ...stored(planeM),
      },
    ],
    [
      'a crop-favoring axis',
      {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: false,
        trackFromSolarHour: 0,
        trackUntilSolarHour: 24,
        ...stored(planeM),
      },
    ],
    [
      'a sloped axis',
      {
        mode: 'single-axis-tilted',
        axisTiltDeg: degrees(20),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: false,
        ...stored(planeM),
      },
    ],
    [
      'a sloped axis that climbs the other way',
      {
        mode: 'single-axis-tilted',
        axisTiltDeg: degrees(-15),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: false,
        ...stored(planeM),
      },
    ],
  ]
  /** At rest, and at the stop each way, and between: (sun elevation, sun azimuth) */
  const SUNS = [
    [-10, 0],
    [5, 180],
    [5, 0],
    [30, 150],
    [60, 200],
  ] as const

  it('draws each module where the bake poses it, and leaves the tube and the posts on the axis', () => {
    let drawn = 0
    let lifted = 0
    // 13.6 m of row and modules 1.134 m wide: 12 of them fill it, 20 overfill it and 6 leave half of
    // it empty
    for (const planeM of [0, 0.1, 0.2, 0.35]) {
      for (const [kind, tracker] of trackers(planeM)) {
        for (const modulesPerRow of [6, 12, 20]) {
          const array = makeArray(1, { geometry: { ...geometry, modulesPerRow }, tracker })
          for (const [elevation, azimuth] of SUNS) {
            const label = `${kind}, ${planeM} m, ${modulesPerRow} modules, sun ${elevation} at ${azimuth}`
            const layout = arrayLayout(array, elevation, azimuth, NO_SITE_LATITUDE_DEG)
            const baked = panelSnapshot(
              [array],
              0 as EpochMillis,
              degrees(elevation),
              degrees(azimuth),
              NO_SITE_LATITUDE_DEG,
            ).panels
            const normal = baked[0]?.normal
            if (normal === undefined) throw new Error('the array has no module')
            // the axis the bake poses is each baked module's middle taken back down its normal by
            // the height, and it runs through the first and the last of them
            const middles = baked.map((panel) =>
              mean(panel.corners.vertices.map((c): Vec3 => [c.xM, c.yM, c.zM])),
            )
            const axisPoints = middles.map(
              (m): Vec3 => [
                m[0] - planeM * normal.x,
                m[1] - planeM * normal.y,
                m[2] - planeM * normal.z,
              ],
            )
            const first = axisPoints[0]
            const last = axisPoints[axisPoints.length - 1]
            if (first === undefined || last === undefined)
              throw new Error('the array has no module')
            const origin = mean(axisPoints)
            const length = Math.hypot(last[0] - first[0], last[1] - first[1], last[2] - first[2])
            const dir: Vec3 = [
              (last[0] - first[0]) / length,
              (last[1] - first[1]) / length,
              (last[2] - first[2]) / length,
            ]
            // the point of the axis a drawn point stands over, and how far off it the point stands
            const offAxis = (point: Vec3): { readonly onAxis: Vec3; readonly off: Vec3 } => {
              const q = inBake(point)
              const s =
                (q[0] - origin[0]) * dir[0] +
                (q[1] - origin[1]) * dir[1] +
                (q[2] - origin[2]) * dir[2]
              const onAxis: Vec3 = [
                origin[0] + dir[0] * s,
                origin[1] + dir[1] * s,
                origin[2] + dir[2] * s,
              ]
              return { onAxis, off: [q[0] - onAxis[0], q[1] - onAxis[1], q[2] - onAxis[2]] }
            }

            // each column's modules are stacked up the slope about the plane's middle, so their
            // mean is the middle of the quad that covers the whole stack: the plane's height off
            // the axis along the normal, wherever along the axis the column stands
            const columns = new Map<number, Vec3[]>()
            for (const module of layout.modules) {
              columns.set(module.columnIndex, [
                ...(columns.get(module.columnIndex) ?? []),
                module.position,
              ])
            }
            expect(columns.size, label).toBe(modulesPerRow)
            for (const [column, stack] of columns) {
              const { off } = offAxis(mean(stack))
              expect(off[0], `${label} east`).toBeCloseTo(planeM * normal.x, 9)
              expect(off[1], `${label} north`).toBeCloseTo(planeM * normal.y, 9)
              expect(off[2], `${label} up`).toBeCloseTo(planeM * normal.z, 9)
              // where the modules fill the row the bake spaces its quads as the picture spaces its
              // modules, and each column stands at its quad's middle
              const middle = middles[column]
              if (modulesPerRow === 12 && middle !== undefined) {
                const there = inBake(mean(stack))
                for (const axis of [0, 1, 2] as const) {
                  expect(there[axis], `${label} column ${column}`).toBeCloseTo(middle[axis], 9)
                }
              }
              drawn += 1
            }

            // the tube and every post's top stand on the axis, at the same height
            const onTheAxis = (point: Vec3, what: string) => {
              const { onAxis } = offAxis(point)
              const q = inBake(point)
              expect(q[2], `${label}, ${what}'s height`).toBeCloseTo(onAxis[2], 9)
              expect(
                Math.hypot(q[0] - onAxis[0], q[1] - onAxis[1]),
                `${label}, ${what} off the axis`,
              ).toBeLessThan(1e-9)
            }
            const [tube] = layout.torqueTubes
            if (tube === undefined) throw new Error('the array has no torque tube')
            onTheAxis(tube, 'tube')
            layout.posts.forEach((post, index) => {
              onTheAxis([post[0], layout.postHeightsM[index] ?? Number.NaN, post[2]], 'post')
            })

            // the surface the modules tile stands the height off the axis along the baked normal,
            // at every corner
            const quad = layout.collectors[0]
            if (quad === undefined) throw new Error('the array has no collector')
            for (const corner of quad) {
              const { off } = offAxis(corner)
              const along = off[0] * normal.x + off[1] * normal.y + off[2] * normal.z
              expect(along, `${label}, the collector's distance from the axis`).toBeCloseTo(
                planeM,
                9,
              )
            }
            if (planeM > 0) lifted += 1
          }
        }
      }
    }
    expect(drawn).toBe(4 * 4 * (6 + 12 + 20) * 5)
    expect(lifted).toBe(3 * 4 * 3 * 5)
  })

  it('draws an array that stores nothing at the default for its module stack', () => {
    // the default module is 1.762 m high under a 3.524 m collector, which is two high and 0.2 m
    for (const [kind, tracker] of trackers(undefined)) {
      const array = makeArray(1, { geometry, tracker })
      const explicit = makeArray(1, {
        geometry,
        tracker: { ...tracker, panelsAboveAxisM: meters(0.2) } as TrackerConfig,
      })
      for (const [elevation, azimuth] of SUNS) {
        expect(
          arrayLayout(array, elevation, azimuth, NO_SITE_LATITUDE_DEG),
          `${kind} at ${elevation}, ${azimuth}`,
        ).toEqual(arrayLayout(explicit, elevation, azimuth, NO_SITE_LATITUDE_DEG))
      }
    }
  })

  it('stands a fixed row and a dual-axis column on their own axes', () => {
    for (const tracker of [
      { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(180) },
      { mode: 'dual-axis', maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    ] as const) {
      const array = makeArray(1, { geometry, tracker })
      expect(panelsAboveAxisM(array)).toBe(0)
      const layout = arrayLayout(array, 40, 150, NO_SITE_LATITUDE_DEG)
      // a fixed row's modules are drawn about the tube, the mean of a column of them on it
      const [tube] = layout.torqueTubes
      const middle = mean(layout.modules.filter((m) => m.columnIndex === 0).map((m) => m.position))
      expect(middle[1]).toBeCloseTo(tube?.[1] ?? Number.NaN, 9)
    }
  })
})

describe('colormap', () => {
  it('runs viridis dark to light without a rainbow hue wrap', () => {
    const low = viridis(0)
    const high = viridis(1)
    expect(low[0]).toBeLessThan(high[0])
    expect(low[1]).toBeLessThan(high[1])
    expect(viridis(-5)[0]).toBe(low[0])
    expect(viridis(5)[0]).toBe(high[0])
  })
})

describe('overlay field', () => {
  it('reports an empty field with no raster and still names the channel', () => {
    const field = overlayField(null, 'dli', 'annual')
    expect(field.values).toBeNull()
    // the period is in the name: the bed table reads the growing season, so without it a bed can
    // seem to get more than the map's top number
    expect(field.label).toBe('Daily light integral, whole-year average')
    expect(field.unit).toBe('mol/m²/d')
  })
})

describe('store', () => {
  it('starts with a plot that renders before any site is resolved', () => {
    const state = useAppStore.getState()
    expect(state.plot?.arrays.length).toBeGreaterThan(0)
    expect(state.site.status).toBe('idle')
    expect(state.raster.status).toBe('idle')
  })

  it('reports simulation unavailable when the bake fails', async () => {
    await useAppStore.getState().runFinal()
    const raster = useAppStore.getState().raster
    expect(raster.status).toBe('error')
    if (raster.status === 'error') expect(raster.message.length).toBeGreaterThan(0)
  })

  it('recomputes derived metrics on every array edit', () => {
    const array = makeArray(1)
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, pitchM: meters(4) },
    })
    const stored = useAppStore.getState().plot?.arrays.find((a) => a.id === array.id)
    expect(stored?.derived.groundCoverRatio).toBeCloseTo(array.geometry.collectorWidthM / 4, 6)
  })

  it('makes a row as long as its panels when the panels per row change', () => {
    const array = makeArray(1)
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, modulesPerRow: 20 },
    })
    const stored = useAppStore.getState().plot?.arrays.find((a) => a.id === array.id)
    expect(stored?.geometry.rowLengthM).toBeCloseTo(20 * array.module.widthM, 9)
  })

  it('leaves a row as long as it was while the panel width field is cleared', () => {
    const array = makeArray(1)
    useAppStore.getState().upsertArray({ ...array, module: { ...array.module, widthM: meters(0) } })
    const stored = useAppStore.getState().plot?.arrays.find((a) => a.id === array.id)
    expect(stored?.geometry.rowLengthM).toBe(array.geometry.rowLengthM)
  })
  it('commits a drawn polygon into a new bed and returns to select mode', () => {
    const store = useAppStore.getState()
    const before = store.plot?.beds.length ?? 0
    store.setMode('draw-bed')
    store.pushDraftVertex(vec2(0, 0))
    store.pushDraftVertex(vec2(2, 0))
    store.pushDraftVertex(vec2(2, 2))
    store.commitDraft()
    const after = useAppStore.getState()
    expect(after.plot?.beds.length).toBe(before + 1)
    expect(after.mode).toBe('select')
    expect(after.draft.length).toBe(0)
  })

  /*
    The plot opens with Bed 1, 2 and 3. Removing the middle one leaves a list of length two, so a
    `beds.length + 1` rule would name the next bed "Bed 3", an id Bed 3 is still using
  */
  it('gives a drawn bed an id no surviving bed already holds', () => {
    const store = useAppStore.getState()
    const middle = store.plot?.beds[1]?.id
    expect(middle).toBeDefined()
    store.removeBed(middle as NonNullable<typeof middle>)
    const survivors = useAppStore.getState().plot?.beds ?? []
    expect(survivors.length).toBe(2)

    const drawing = useAppStore.getState()
    drawing.setMode('draw-bed')
    drawing.pushDraftVertex(vec2(0, 0))
    drawing.pushDraftVertex(vec2(2, 0))
    drawing.pushDraftVertex(vec2(2, 2))
    drawing.commitDraft()

    const beds = useAppStore.getState().plot?.beds ?? []
    expect(beds.length).toBe(3)
    // the whole point: three beds and three distinct ids
    expect(new Set(beds.map((bed) => bed.id)).size).toBe(3)
  })

  it('cancels an in-flight bake back to idle', () => {
    useAppStore.getState().cancel()
    expect(useAppStore.getState().progress).toBeNull()
  })

  // corners clicked top-left, top-right, bottom-left, bottom-right are a bow-tie in click order,
  // a self-cross whose area is near zero. The area should still be the 6 by 4 rectangle the
  // drawer meant
  it('untangles a bed drawn as a bow-tie into the rectangle it was meant to be', () => {
    const store = useAppStore.getState()
    store.setMode('draw-bed')
    store.pushDraftVertex(vec2(0, 4))
    store.pushDraftVertex(vec2(6, 4))
    store.pushDraftVertex(vec2(0, 0))
    store.pushDraftVertex(vec2(6, 0))
    store.commitDraft()
    const beds = useAppStore.getState().plot?.beds ?? []
    const bed = beds[beds.length - 1]
    expect(bed).toBeDefined()
    if (bed) expect(polygonAreaM2(bed.footprint)).toBeCloseTo(24, 6)
  })

  it('untangles a plot boundary drawn as a bow-tie into the rectangle it was meant to be', () => {
    const store = useAppStore.getState()
    store.setMode('draw-plot')
    store.pushDraftVertex(vec2(0, 4))
    store.pushDraftVertex(vec2(6, 4))
    store.pushDraftVertex(vec2(0, 0))
    store.pushDraftVertex(vec2(6, 0))
    store.commitDraft()
    const plot = useAppStore.getState().plot
    expect(plot).toBeDefined()
    if (plot) expect(polygonAreaM2(plot.boundary)).toBeCloseTo(24, 6)
  })
})

describe('a single-axis tracker follows its rows', () => {
  const id = makeArray(2).id

  const singleAxis = (
    axisAzimuthDeg: number,
    patch: Partial<SingleAxisTracking> = {},
  ): SingleAxisTracking => ({
    mode: 'single-axis-horizontal-ns',
    axisTiltDeg: degrees(0),
    axisAzimuthDeg: degrees(axisAzimuthDeg),
    maxRotationDeg: degrees(60),
    backtracking: false,
    ...patch,
  })

  const stored = (): PvArray => {
    const array = useAppStore.getState().plot?.arrays.find((a) => a.id === id)
    if (array === undefined) throw new Error('the plot has no array 2')
    return array
  }

  const axisOf = (array: PvArray): number => {
    if (!isSingleAxisTracker(array.tracker)) throw new Error(`${array.tracker.mode} has no axis`)
    return array.tracker.axisAzimuthDeg
  }

  // a fresh store for each scenario, since a test can run several. The plot has no array 2 yet,
  // so this first write has none to follow and is stored as given
  const seed = (rowAzimuthDeg: number, tracker: TrackerConfig): void => {
    resetAppStore()
    useAppStore.getState().upsertArray(
      makeArray(2, {
        geometry: { ...DEFAULT_ROW_GEOMETRY, rowAzimuthDeg: degrees(rowAzimuthDeg) },
        tracker,
      }),
    )
  }

  // what the "Direction the rows run" field writes: the stored array with only its rows changed
  const turnRows = (rowAzimuthDeg: number): PvArray => {
    const array = stored()
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, rowAzimuthDeg: degrees(rowAzimuthDeg) },
    })
    return stored()
  }

  const axisAfter = (rows: number, tracker: TrackerConfig, ...typed: readonly number[]): number => {
    seed(rows, tracker)
    for (const direction of typed) turnRows(direction)
    return axisOf(stored())
  }

  it('turns the axis with the rows, so the panels stay square to them', () => {
    seed(180, singleAxis(180))
    const array = turnRows(160)
    // the stop and the backtracking flag stay as they were
    expect(array.tracker).toEqual(singleAxis(160))
    // sun at elevation 30 and azimuth 100: the panels face a quarter turn from rows running 160,
    // where an axis left at 180 gave 90, which is 20 off square
    expect(
      surfaceOrientation(array, degrees(30), degrees(100), NO_SITE_LATITUDE_DEG).surfaceAzimuthDeg,
    ).toBe(70)
  })

  it('lands on each direction as it is typed, one keystroke at a time', () => {
    // typing 160 passes through 1 and 16. The axis is set from the new rows, so a decimal like
    // 33.3 comes out exact
    for (const keystrokes of [
      [1, 16, 160],
      [3, 33, 33.3],
    ]) {
      seed(180, singleAxis(180))
      for (const typed of keystrokes) expect(axisOf(turnRows(typed))).toBe(typed)
    }
  })

  it('keeps the sense a level axis had along the rows', () => {
    // the layout search writes rows at 0 with the axis at the equator-facing 180
    expect(axisAfter(0, singleAxis(180), 20)).toBe(200)
    expect(axisAfter(0, singleAxis(180), 350)).toBe(170)
  })

  it('lands a sloped axis with its low end toward the equator, whichever end was low', () => {
    const sloped = (axisAzimuthDeg: number, axisTiltDeg = 20): TrackerConfig =>
      singleAxis(axisAzimuthDeg, { mode: 'single-axis-tilted', axisTiltDeg: degrees(axisTiltDeg) })
    // where an axis at `was` lands when rows at 0 turn to `typed`, in a store at `latitudeDeg`
    const landed = (latitudeDeg: number, was: number, typed: number, axisTiltDeg = 20): number => {
      seed(0, sloped(was, axisTiltDeg))
      const { location, setLocation } = useAppStore.getState()
      setLocation({ ...location, latitudeDeg: degreesLatitude(latitudeDeg) }, 'a place')
      return axisOf(turnRows(typed))
    }
    for (const was of [0, 180]) {
      // the equator is to the south at 42 degrees north and to the north at 34 degrees south
      expect(landed(42, was, 350)).toBe(170)
      expect(landed(42, was, 20)).toBe(200)
      expect(landed(-34, was, 350)).toBe(350)
      expect(landed(-34, was, 20)).toBe(20)
    }
    // a negative tilt climbs toward its azimuth, so the axis points away from the equator and
    // the low end still looks to it
    for (const was of [0, 180]) {
      expect(landed(42, was, 350, -15)).toBe(350)
      expect(landed(42, was, 20, -15)).toBe(20)
      expect(landed(-34, was, 350, -15)).toBe(170)
      expect(landed(-34, was, 20, -15)).toBe(200)
    }
    // rows exactly east to west look to it neither way, so the low end is the way the number
    // points, whichever end was low and whatever was typed on the way to it
    for (const latitudeDeg of [42, -34]) {
      for (const was of [0, 180]) {
        expect(landed(latitudeDeg, was, 90)).toBe(90)
        expect(landed(latitudeDeg, was, 270)).toBe(270)
      }
      landed(latitudeDeg, 180, 9)
      expect(axisOf(turnRows(90))).toBe(90)
    }
    // the tilt and the rest of the tracker stay as they were
    landed(42, 0, 350)
    expect(stored().tracker).toEqual({ ...sloped(0), axisAzimuthDeg: degrees(170) })
    // rows typed as 360 are rows at 0, and the axis is stored as 0
    expect(landed(-34, 180, 360)).toBe(0)
    // a crop-favoring tracker is posed level whatever tilt it stores, so it keeps the sense it had,
    // where a sloped axis at this latitude would land on 350
    seed(0, {
      ...singleAxis(180, { axisTiltDeg: degrees(20) }),
      mode: 'single-axis-crop-favoring',
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    })
    const { location, setLocation } = useAppStore.getState()
    setLocation({ ...location, latitudeDeg: degreesLatitude(-34) }, 'a place')
    expect(axisOf(turnRows(350))).toBe(170)
  })

  it('lands an axis that stood off its rows onto them at the next row edit', () => {
    // a design saved before the axis followed its rows: rows at 160 and the axis at 180
    seed(160, singleAxis(180))
    const array = stored()
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, pitchM: meters(10) },
    })
    // an edit that leaves the rows alone leaves the axis alone
    expect(stored().geometry.pitchM).toBe(10)
    expect(axisOf(stored())).toBe(180)
    expect(axisOf(turnRows(170))).toBe(170)
    // the axis that ran the other way along the rows lands on them the other way
    expect(axisAfter(160, singleAxis(0), 170)).toBe(350)
    // the sense is read against the rows the axis stood off, so it holds through a far turn
    expect(axisAfter(160, singleAxis(180), 0)).toBe(0)
    // a direction that isn't a number leaves the axis where it was, and the next one lands it
    expect(axisAfter(180, singleAxis(180), Number.NaN, 160)).toBe(160)
    // a quarter turn off counts as the same way, and a degree past it as the opposite way
    expect(axisAfter(0, singleAxis(90), 20)).toBe(20)
    expect(axisAfter(0, singleAxis(270), 20)).toBe(20)
    expect(axisAfter(0, singleAxis(91), 20)).toBe(200)
    expect(axisAfter(0, singleAxis(269), 20)).toBe(200)
  })

  it('leaves a dual-axis tracker as it was passed', () => {
    const dual: TrackerConfig = {
      mode: 'dual-axis',
      maxRotationDeg: degrees(60),
      minElevationDeg: degrees(5),
    }
    seed(90, dual)
    const array = turnRows(160)
    expect(array.geometry.rowAzimuthDeg).toBe(160)
    expect(array.tracker).toEqual(dual)
  })

  it('keeps an axis the caller wrote together with new rows', () => {
    seed(180, singleAxis(180))
    const array = stored()
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, rowAzimuthDeg: degrees(160) },
      tracker: singleAxis(200),
    })
    expect(stored().geometry.rowAzimuthDeg).toBe(160)
    expect(axisOf(stored())).toBe(200)
  })
})

describe('a fixed row and the way its panels face', () => {
  const stored = (): PvArray => {
    const array = useAppStore.getState().plot?.arrays[0]
    if (array === undefined) throw new Error('the plot has no array')
    return array
  }
  const facingOf = ({ tracker }: PvArray): number => {
    if (tracker.mode !== 'fixed') throw new Error(`${tracker.mode} has no facing of its own`)
    return tracker.surfaceAzimuthDeg
  }
  const typeRows = (deg: number): void => {
    const array = stored()
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, rowAzimuthDeg: degrees(deg) },
    })
  }
  const typeFacing = (deg: number): void => {
    useAppStore.getState().upsertArray({
      ...stored(),
      tracker: { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(deg) },
    })
  }
  const settleAt = (latitudeDeg: number): void => {
    const { location, setLocation } = useAppStore.getState()
    setLocation({ ...location, latitudeDeg: degreesLatitude(latitudeDeg) }, 'a place')
  }

  it.each([
    [42, [8, 80], 170],
    [42, [1, 16, 160], 250],
    [42, [2, 27, 270], 180],
    [42, [0], 90],
    [-34, [8, 80], 350],
    [-34, [1, 16, 160], 70],
  ])('at latitude %d, rows typed as %p face their panels %d', (latitudeDeg, keystrokes, facing) => {
    settleAt(latitudeDeg)
    for (const typed of keystrokes) typeRows(typed)
    expect(facingOf(stored())).toBe(facing)
  })

  it('turns the rows under a facing that was typed', () => {
    for (const [keystrokes, rows] of [
      [[1, 13, 135], 45],
      [[9, 90], 0],
      [[2, 27, 270], 0],
      [[0], 90],
    ] as const) {
      for (const typed of keystrokes) typeFacing(typed)
      expect(stored().geometry.rowAzimuthDeg).toBe(rows)
      expect(facingOf(stored())).toBe(keystrokes.at(-1) ?? Number.NaN)
    }
    // a facing away from the equator is square to its rows, so an edit elsewhere leaves it
    const array = stored()
    useAppStore.getState().upsertArray({
      ...array,
      geometry: { ...array.geometry, pitchM: meters(10) },
    })
    expect(facingOf(stored())).toBe(0)
  })

  /** Sheared panels lose area in the light check, which the 3D view and the electricity don't show */
  it('keeps every panel whole in the light check', () => {
    const overheadM2 = (): number =>
      panelSnapshot([stored()], 0 as EpochMillis, degrees(60), degrees(180), NO_SITE_LATITUDE_DEG)
        .panels.map(({ corners }) => ringAreaM2(corners.vertices))
        .reduce((sum, area) => sum + area, 0)
    const { collectorWidthM, rowLengthM, rowCount } = stored().geometry
    const whole = collectorWidthM * rowLengthM * rowCount * Math.cos((25 * Math.PI) / 180)
    expect(overheadM2()).toBeCloseTo(whole, 6)
    for (const rows of [80, 45, 0]) {
      typeRows(rows)
      expect(overheadM2()).toBeCloseTo(whole, 6)
    }
    typeFacing(135)
    expect(overheadM2()).toBeCloseTo(whole, 6)
  })
})
