import { describe, expect, it } from 'bun:test'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import { DEFAULT_MODULE, makeArray, makePlot } from '../state/defaults'
import { arrayLayout, rowStrips } from '../state/derive'
import type { House, Obstruction } from '../types/garden'
import { obstructionId } from '../types/ids'
import type { PvArray, TrackerConfig } from '../types/pv'
import { degrees, fraction, meters } from '../types/units'
import { houseFootprints, housesOf, overlapNotices, overlapsAHouse, rowsFootprint } from './overlap'

const houseAt = (index: number, xM: number, yM: number, widthM: number, depthM: number): House => ({
  id: obstructionId(`house-${index}`),
  kind: 'house',
  label: `House ${index}`,
  footprint: polygonOf(rectangleRing(vec2(xM, yM), widthM, depthM)),
  heightM: meters(6),
})

const treeAt = (
  index: number,
  xM: number,
  yM: number,
  widthM: number,
  depthM: number,
): Obstruction => ({
  id: obstructionId(`tree-${index}`),
  kind: 'tree',
  label: `Tree ${index}`,
  footprint: polygonOf(rectangleRing(vec2(xM, yM), widthM, depthM)),
  crownBaseM: meters(2),
  heightM: meters(6),
  evergreen: false,
  transmittance: fraction(0.5),
  leaflessTransmittance: fraction(0.9),
})

describe('housesOf / houseFootprints', () => {
  it('keeps only the houses among a set of obstructions, trees included but never policed', () => {
    const house = houseAt(1, 0, 0, 4, 4)
    const tree = treeAt(1, 20, 20, 3, 3)
    expect(housesOf([house, tree])).toEqual([house])
    const plot = { ...makePlot(), obstructions: [tree, house] }
    expect(houseFootprints(plot)).toEqual([house])
  })
})

describe('overlapsAHouse', () => {
  it("names the house a footprint overlaps, and is clear of one it doesn't reach", () => {
    const near = houseAt(1, 0, 0, 4, 4)
    const far = houseAt(2, 50, 50, 4, 4)
    const footprint = polygonOf(rectangleRing(vec2(0, 0), 2, 2))
    expect(overlapsAHouse(footprint, [far])).toBeNull()
    expect(overlapsAHouse(footprint, [far, near])).toEqual(near)
  })
})

describe('rowsFootprint', () => {
  it('spans across the rows by the pitch and collector width, and along them by the row length', () => {
    const footprint = rowsFootprint({
      collectorWidthM: meters(2),
      pitchM: meters(4),
      rowLengthM: meters(6),
      rowCount: 3,
      modulesPerRow: 4,
      clearanceHeightM: meters(2),
      rowAzimuthDeg: degrees(90),
      originM: vec2(0, 0),
    })
    const xs = footprint.exterior.map((p) => p.xM as number)
    const ys = footprint.exterior.map((p) => p.yM as number)
    // rows running east-west (90 deg) step north-south: the along-row length (6) lands on x,
    // the across-row span ((3-1)*4 + 2 = 10) lands on y
    expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(6, 6)
    expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(10, 6)
  })
})

describe('overlapNotices', () => {
  it('reads one sentence for a bed inside a house and one for an array whose rows run through it', () => {
    const plot = makePlot()
    const bed = plot.beds[1]
    if (bed === undefined) throw new Error('the fixture plot carries no second bed')
    // House 1 contains Bed 2 and the middle row of Array 1 outright
    const house = houseAt(1, 0, 0, 10, 3)
    const array = makeArray(1, {
      geometry: {
        collectorWidthM: meters(2),
        pitchM: meters(4),
        rowLengthM: meters(4 * DEFAULT_MODULE.widthM),
        rowCount: 3,
        modulesPerRow: 4,
        clearanceHeightM: meters(2),
        rowAzimuthDeg: degrees(90),
        originM: vec2(0, 0),
      },
    })
    const withHouse = { ...plot, arrays: [array], obstructions: [house] }
    expect(overlapNotices(withHouse)).toEqual([
      'Bed 2 stands inside House 1. The light check reads no light under its roof.',
      "Array 1's rows run through House 1. The panels are drawn through its walls, and the light check includes the house's shade.",
    ])
  })

  /** Two rows 2 m wide running east to west, their center lines 4 m north and 4 m south */
  const rowsAtFour = makeArray(1, {
    geometry: {
      collectorWidthM: meters(2),
      pitchM: meters(8),
      rowLengthM: meters(4 * DEFAULT_MODULE.widthM),
      rowCount: 2,
      modulesPerRow: 4,
      clearanceHeightM: meters(2),
      rowAzimuthDeg: degrees(90),
      originM: vec2(0, 0),
    },
  })
  const noticesWithHouseAt = (yM: number): readonly string[] =>
    overlapNotices({
      ...makePlot(),
      beds: [],
      arrays: [rowsAtFour],
      obstructions: [houseAt(1, 0, yM, 4, 4)],
    })

  it('says nothing about a house that stands wholly in the aisle between two rows', () => {
    expect(noticesWithHouseAt(0)).toEqual([])
  })

  it.each([
    ['standing under a row', 4],
    ['reaching from the aisle under a row', 2],
  ])('reads the sentence for a house %s', (_, yM) => {
    expect(noticesWithHouseAt(yM)).toEqual([
      "Array 1's rows run through House 1. The panels are drawn through its walls, and the light check includes the house's shade.",
    ])
  })

  /** Three rows standing upright, north to south and 8 m apart, as the layout search builds them */
  const uprightRows = makeArray(1, {
    geometry: {
      collectorWidthM: meters(2.268),
      pitchM: meters(8),
      rowLengthM: meters(12 * DEFAULT_MODULE.widthM),
      rowCount: 3,
      modulesPerRow: 12,
      clearanceHeightM: meters(1),
      rowAzimuthDeg: degrees(0),
      originM: vec2(0, 0),
    },
    tracker: { mode: 'fixed', tiltDeg: degrees(90), surfaceAzimuthDeg: degrees(90) },
  })
  const noticesFor = (array: PvArray, house: House): readonly string[] =>
    overlapNotices({ ...makePlot(), beds: [], arrays: [array], obstructions: [house] })

  // the middle row is a wall on x = 0, and the house is 2 m across
  it.each([0.1, 1])('says nothing about a house %p m beside an upright row', (gapM) => {
    expect(noticesFor(uprightRows, houseAt(1, gapM + 1, 0, 2, 4))).toEqual([])
  })

  it.each([
    ['that an upright row passes through', 0.5, 2, 4],
    ['holding a whole upright row', 0, 4, 20],
  ])('reads the sentence for a house %s', (_, xM, widthM, depthM) => {
    expect(noticesFor(uprightRows, houseAt(1, xM, 0, widthM, depthM))).toHaveLength(1)
  })

  it('takes a tilted fixed row as wide as the picture draws it', () => {
    const array = makeArray(1)
    // the middle row's north edge as drawn: the scene's z runs south
    const row = arrayLayout(array, 45, 180, 40).collectors[1]
    if (row === undefined) throw new Error('the default array draws no middle row')
    const edgeM = Math.max(...row.map(([, , z]) => -z))
    const withWallAt = (yM: number) => noticesFor(array, houseAt(1, 0, yM + 2, 4, 4))
    expect(withWallAt(edgeM + 0.05)).toEqual([])
    expect(withWallAt(edgeM - 0.05)).toHaveLength(1)
  })

  it('takes a tracker as wide as it lies flat', () => {
    const array = makeArray(1, {
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(90),
        maxRotationDeg: degrees(55),
        backtracking: true,
      },
    })
    const wallM = array.geometry.collectorWidthM / 2 - 0.05
    expect(noticesFor(array, houseAt(1, 0, wallM + 2, 4, 4))).toHaveLength(1)
  })

  // only a fixed row narrows in plan: every turning mode keeps the collector's full width
  const axis = { axisAzimuthDeg: degrees(90), maxRotationDeg: degrees(55), backtracking: true }
  it.each<[string, TrackerConfig]>([
    [
      'a dual-axis mount',
      { mode: 'dual-axis', maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    ],
    [
      'a crop-favoring tracker',
      {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: degrees(0),
        trackFromSolarHour: 11,
        trackUntilSolarHour: 15,
        ...axis,
      },
    ],
    [
      'a tracker on a sloped axis',
      { mode: 'single-axis-tilted', axisTiltDeg: degrees(20), ...axis },
    ],
  ])('takes every row of %s as wide as the collector', (_, tracker) => {
    const array = makeArray(1, { tracker })
    const strips = rowStrips(array)
    expect(strips).toHaveLength(array.geometry.rowCount)
    // these rows run east to west, so a strip's width is its span from north to south
    for (const strip of strips) {
      const ys = strip.exterior.map((p) => p.yM as number)
      expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(array.geometry.collectorWidthM, 6)
    }
  })

  it("says nothing when there's no house, or when nothing on the plot reaches one", () => {
    const plot = makePlot()
    expect(overlapNotices(plot)).toEqual([])
    const clearHouse = houseAt(1, 100, 100, 4, 4)
    expect(overlapNotices({ ...plot, obstructions: [clearHouse] })).toEqual([])
  })

  it("never flags a bed standing under a tree: a tree isn't policed", () => {
    const plot = makePlot()
    const bed = plot.beds[0]
    if (bed === undefined) throw new Error('the fixture plot carries no bed')
    const tree = treeAt(
      1,
      bed.footprint.exterior[0]?.xM ?? 0,
      bed.footprint.exterior[0]?.yM ?? 0,
      20,
      20,
    )
    expect(overlapNotices({ ...plot, obstructions: [tree] })).toEqual([])
  })
})
