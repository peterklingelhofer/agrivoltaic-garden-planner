import { beforeEach, describe, expect, it } from 'bun:test'
import { viridis } from './colormap'
import { DEFAULT_ROW_GEOMETRY, makeArray } from './defaults'
import { arrayLayout } from './derive'
import {
  polygonAreaM2,
  polygonOf,
  pointInPolygon,
  rectangleOf,
  rectangleRing,
  toSceneXZ,
  vec2,
} from './geom'
import { overlayField } from './overlay'
import { resetAppStore, useAppStore } from './store'
import { sunVector } from './sun'
import { derivedArrayMetrics, surfaceOrientation } from '../sim/geometry'
import {
  isSingleAxisTracker,
  type PvArray,
  type SingleAxisTracking,
  type TrackerConfig,
} from '../types/pv'
import { degrees, degreesLatitude, meters } from '../types/units'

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
    const array = makeArray(1, {
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(55),
        backtracking: true,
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

  it('keeps the sense the axis had along the rows', () => {
    // the layout search writes rows at 0 with the axis at the equator-facing 180
    expect(axisAfter(0, singleAxis(180), 20)).toBe(200)
    expect(axisAfter(0, singleAxis(180), 350)).toBe(170)
    // a tilted axis keeps its tilt, and its sense says which end is low
    const tilted = singleAxis(180, { mode: 'single-axis-tilted', axisTiltDeg: degrees(20) })
    seed(0, tilted)
    expect(turnRows(350).tracker).toEqual({ ...tilted, axisAzimuthDeg: degrees(170) })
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

  it('leaves a fixed-tilt or dual-axis tracker as it was passed', () => {
    const fixed: TrackerConfig = {
      mode: 'fixed',
      tiltDeg: degrees(25),
      surfaceAzimuthDeg: degrees(180),
    }
    const dual: TrackerConfig = {
      mode: 'dual-axis',
      maxRotationDeg: degrees(60),
      minElevationDeg: degrees(5),
    }
    for (const passed of [fixed, dual]) {
      seed(90, passed)
      const array = turnRows(160)
      expect(array.geometry.rowAzimuthDeg).toBe(160)
      expect(array.tracker).toEqual(passed)
    }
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
