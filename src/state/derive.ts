import {
  axisClimbM,
  axisFrame,
  derivedArrayMetrics,
  edgeHeightsAboutAxisM,
  equatorFacingAzimuth,
  minClearanceHeightM,
  panelsAboveAxisM,
  slopedAxisOf,
  surfaceOrientation,
} from '../sim/geometry'
import { normalizeDegrees } from '../sim/math'
import { isSingleAxisTracker, type PvArray, type SingleAxisTracking } from '../types/pv'
import { degrees, degreesLatitude, meters, type Degrees } from '../types/units'

const DEG = Math.PI / 180

/**
 * A tracker's rows pass through flat, so its pitch is at least the collector width. Its axis
 * stands at least as high as the lower edge dips at the stop, so no edge goes underground
 */
const settled = (array: PvArray): PvArray => {
  if (array.tracker.mode === 'fixed') return array
  const { clearanceHeightM, collectorWidthM, pitchM } = array.geometry
  const floorM = minClearanceHeightM(array)
  if (clearanceHeightM >= floorM && pitchM >= collectorWidthM) return array
  return {
    ...array,
    geometry: {
      ...array.geometry,
      clearanceHeightM: meters(Math.max(clearanceHeightM, floorM)),
      pitchM: meters(Math.max(pitchM, collectorWidthM)),
    },
  }
}

export const withDerived = (array: PvArray): PvArray => {
  const next = settled(array)
  return { ...next, derived: derivedArrayMetrics(next) }
}

/**
 * A single-axis tracker's torque tube lies along its rows, so when the rows turn its axis turns
 * with them. A level axis keeps its sense, the one of the two ways along the row it already ran.
 * Both senses occur: the layout search writes rows at 0 with the axis at the equator-facing 180.
 * An axis that stood off its rows lands on them in the nearer sense. A sloped axis descends toward
 * its azimuth at a positive tilt and climbs toward it at a negative one, and the editor has no
 * field for which end is low, so it lands with its low end the way along the new rows that looks
 * to the equator, whichever end was low. Rows that run exactly east to west look to the equator
 * neither way, and a sloped axis on them keeps its sense as a level one does. The number field
 * writes every keystroke (typing 160 passes through 1 and 16), which is why the sense rule reads
 * the previous array and can't be derived from the new one alone
 */
export const withAxisAlongRows = (
  array: PvArray,
  previous: PvArray | undefined,
  latitudeDeg: number,
): PvArray => {
  if (previous === undefined) return array
  const { tracker } = array
  const was = previous.tracker
  if (!isSingleAxisTracker(tracker) || !isSingleAxisTracker(was)) return array
  const rowAzimuthDeg = array.geometry.rowAzimuthDeg
  const wasRowAzimuthDeg = previous.geometry.rowAzimuthDeg
  // a row direction that isn't a number leaves the axis alone: an axis of NaN never equals
  // itself, so it would read as the caller's own at every later edit
  if (rowAzimuthDeg === wasRowAzimuthDeg || !Number.isFinite(rowAzimuthDeg)) return array
  // a caller that turned the axis itself keeps what it wrote
  if (tracker.axisAzimuthDeg !== was.axisAzimuthDeg) return array
  // a sloped axis lands with its low end toward the equator, except on rows exactly east to west,
  // which look to it neither way and fall to the sense the axis had. Sloped is as the pose reads
  // it, so a crop-favoring tracker, posed level whatever tilt it stores, keeps its sense too
  const facingOffsetDeg = normalizeDegrees(rowAzimuthDeg - equatorFacingAzimuth(latitudeDeg))
  const sloped = slopedAxisOf(tracker)
  if (sloped !== null && facingOffsetDeg !== 90 && facingOffsetDeg !== 270) {
    // a negative tilt climbs toward its azimuth, so its low end is the other way along the rows
    const lowEndDeg = equatorwardAlongRows(rowAzimuthDeg, latitudeDeg)
    const axisAzimuthDeg =
      sloped.axisTiltDeg < 0 ? degrees(normalizeDegrees(lowEndDeg + 180)) : lowEndDeg
    return { ...array, tracker: { ...tracker, axisAzimuthDeg } }
  }
  const offsetDeg = normalizeDegrees(was.axisAzimuthDeg - wasRowAzimuthDeg)
  // an axis exactly square to its rows counts as the same way
  const opposite = offsetDeg > 90 && offsetDeg < 270
  return {
    ...array,
    tracker: {
      ...tracker,
      axisAzimuthDeg: degrees(normalizeDegrees(rowAzimuthDeg + (opposite ? 180 : 0))),
    },
  }
}

/**
 * The way along a row that looks to the equator, which is where a sloped axis has its low end when
 * it's first set. Rows that run east to west look to it neither way and keep their own direction
 */
export const equatorwardAlongRows = (rowAzimuthDeg: Degrees, latitudeDeg: number): Degrees => {
  const offsetDeg = normalizeDegrees(rowAzimuthDeg - equatorFacingAzimuth(latitudeDeg))
  return degrees(normalizeDegrees(rowAzimuthDeg + (offsetDeg > 90 && offsetDeg < 270 ? 180 : 0)))
}

export interface PanelOrientation {
  readonly tiltDeg: number
  readonly surfaceAzimuthDeg: number
  readonly rotationDeg: number
}

/**
 * The pose the scene draws, for a sun at this elevation and azimuth at a site at `latitudeDeg`: the
 * one the light bake and the energy chain pose the panels in, read from the same
 * `surfaceOrientation`
 */
export const panelOrientation = (
  array: PvArray,
  elevationDeg: number,
  azimuthDeg: number,
  latitudeDeg: number,
): PanelOrientation => {
  const pose = surfaceOrientation(
    array,
    degrees(elevationDeg),
    degrees(azimuthDeg),
    degreesLatitude(latitudeDeg),
  )
  return {
    tiltDeg: pose.tiltDeg,
    surfaceAzimuthDeg: pose.surfaceAzimuthDeg,
    rotationDeg: pose.rotationDeg,
  }
}

export interface ModulePlacement {
  readonly key: string
  readonly rowIndex: number
  readonly columnIndex: number
  readonly stackIndex: number
  readonly position: readonly [number, number, number]
}

type Corner = readonly [number, number, number]

/**
 * A row's collector surface, the rectangle its modules tile, as four corners in scene
 * coordinates round the rectangle: along the row from the first to the second, across the slope
 * from the second to the third
 */
export type Quad = readonly [Corner, Corner, Corner, Corner]

export interface ArrayLayout {
  readonly orientation: PanelOrientation
  readonly modules: readonly ModulePlacement[]
  readonly stackCount: number
  readonly posts: readonly (readonly [number, number, number])[]
  /**
   * How tall each post stands, from the ground up to the torque tube. On a sloped axis the posts
   * differ, and this is the tallest of them
   */
  readonly postHeightM: number
  /** Each post's own height, in the order of `posts`: the height of the tube where the post meets it */
  readonly postHeightsM: readonly number[]
  /** One per row, at the middle of its axis */
  readonly torqueTubes: readonly (readonly [number, number, number])[]
  /** One per row: the surface its modules tile, which a line of sight can pass through */
  readonly collectors: readonly Quad[]
  /**
   * The tilt and azimuth of a sloped axis, which the modules and the tube lie along, or null for a
   * row whose axis is level, which `orientation` alone turns
   */
  readonly slopedAxis: { readonly tiltDeg: number; readonly azimuthDeg: number } | null
}

/** How a row's modules are counted and spaced, the same on a level axis and a sloped one */
const moduleGrid = (array: PvArray) => {
  const g = array.geometry
  const stackCount = Math.max(1, Math.round(g.collectorWidthM / array.module.heightM))
  const spanM = Math.min(g.rowLengthM, g.modulesPerRow * array.module.widthM)
  return {
    stackCount,
    slopeStep: g.collectorWidthM / stackCount,
    spanM,
    columnStep: g.modulesPerRow > 0 ? spanM / g.modulesPerRow : 0,
  }
}

/**
 * A row on a sloped axis. The frame is the one the bake poses its quads in (`axisFrame`), read in
 * scene coordinates, which are east, up and south. The axis's low end stands at the clearance
 * height and its high end climbs above it, so the tube lies along the axis, the modules lie along
 * it end to end, and each post stands from the ground to the axis's height at that post
 */
const slopedArrayLayout = (
  array: PvArray,
  orientation: PanelOrientation,
  axis: SingleAxisTracking,
): ArrayLayout => {
  const g = array.geometry
  const { stackCount, slopeStep, spanM, columnStep } = moduleGrid(array)
  const frame = axisFrame(axis.axisTiltDeg, axis.axisAzimuthDeg, degrees(orientation.rotationDeg))
  const toScene = (v: readonly [number, number, number]): Corner => [v[0], v[2], -v[1]]
  const along = toScene(frame.along)
  // the modules stand off the tube along their normal, which is the pose's. The tube and the posts
  // stay on the axis, so only the modules and the surface they tile move
  const planeM = panelsAboveAxisM(array)
  const normal = toScene(frame.normal)
  const onPlane = (point: Corner): Corner =>
    planeM === 0
      ? point
      : [
          point[0] + planeM * normal[0],
          point[1] + planeM * normal[1],
          point[2] + planeM * normal[2],
        ]
  // down the slope: the frame's slope runs from the upper edge to the lower for a positive turn
  const side = orientation.rotationDeg >= 0 ? 1 : -1
  const across = toScene(frame.across)
  const down: Corner = [side * across[0], side * across[1], side * across[2]]
  // the rows step across the rows' own direction
  const step = { x: Math.cos(g.rowAzimuthDeg * DEG), z: Math.sin(g.rowAzimuthDeg * DEG) }
  const ox = g.originM.xM
  const oz = -g.originM.yM
  // the axis is the bake's: it climbs over the row's whole length, which the modules may fall short
  // of, and its middle stands half that climb above its low end, which is at the clearance height
  const middleY = g.clearanceHeightM + axisClimbM(array) / 2
  const modules: ModulePlacement[] = []
  const posts: (readonly [number, number, number])[] = []
  const postHeightsM: number[] = []
  const torqueTubes: (readonly [number, number, number])[] = []
  const collectors: Quad[] = []

  for (let row = 0; row < g.rowCount; row += 1) {
    const rowOffset = (row - (g.rowCount - 1) / 2) * g.pitchM
    const rx = ox + step.x * rowOffset
    const rz = oz + step.z * rowOffset
    torqueTubes.push([rx, middleY, rz])
    // the point the given distance along the axis from the row's middle, and down the slope from it
    const at = (alongM: number, slopeM: number): Corner => [
      rx + along[0] * alongM + down[0] * slopeM,
      middleY + along[1] * alongM + down[1] * slopeM,
      rz + along[2] * alongM + down[2] * slopeM,
    ]
    const reachM = spanM / 2
    const halfM = g.collectorWidthM / 2
    collectors.push([
      onPlane(at(-reachM, -halfM)),
      onPlane(at(reachM, -halfM)),
      onPlane(at(reachM, halfM)),
      onPlane(at(-reachM, halfM)),
    ])
    const postCount = Math.max(2, Math.ceil(spanM / 6) + 1)
    for (let post = 0; post < postCount; post += 1) {
      const t = -spanM / 2 + (post * spanM) / (postCount - 1)
      const top = at(t, 0)
      posts.push([top[0], top[1] / 2, top[2]])
      postHeightsM.push(top[1])
    }
    for (let column = 0; column < g.modulesPerRow; column += 1) {
      const alongOffset = (column - (g.modulesPerRow - 1) / 2) * columnStep
      for (let stack = 0; stack < stackCount; stack += 1) {
        const slope = (stack - (stackCount - 1) / 2) * slopeStep
        modules.push({
          key: `${row}-${column}-${stack}`,
          rowIndex: row,
          columnIndex: column,
          stackIndex: stack,
          position: onPlane(at(alongOffset, slope)),
        })
      }
    }
  }
  return {
    orientation,
    modules,
    stackCount,
    posts,
    postHeightM: Math.max(0, ...postHeightsM),
    postHeightsM,
    torqueTubes,
    collectors,
    slopedAxis: { tiltDeg: axis.axisTiltDeg, azimuthDeg: axis.axisAzimuthDeg },
  }
}

export const arrayLayout = (
  array: PvArray,
  elevationDeg: number,
  azimuthDeg: number,
  latitudeDeg: number,
): ArrayLayout => {
  const orientation = panelOrientation(array, elevationDeg, azimuthDeg, latitudeDeg)
  const sloped = slopedAxisOf(array.tracker)
  if (sloped !== null) return slopedArrayLayout(array, orientation, sloped)
  const g = array.geometry
  const tilt = orientation.tiltDeg * DEG
  const axis = g.rowAzimuthDeg * DEG
  const slopeAz = orientation.surfaceAzimuthDeg * DEG
  const along = { x: Math.sin(axis), z: -Math.cos(axis) }
  const across = { x: Math.cos(axis), z: Math.sin(axis) }
  const downSlope = { x: Math.sin(slopeAz), z: -Math.cos(slopeAz) }
  const { stackCount, slopeStep, spanM, columnStep } = moduleGrid(array)
  const modules: ModulePlacement[] = []
  const posts: (readonly [number, number, number])[] = []
  const torqueTubes: (readonly [number, number, number])[] = []
  const collectors: Quad[] = []
  // down the slope and into the ground by the tilt, the way a module's stack offset is laid
  const slopeDir = [downSlope.x * Math.cos(tilt), -Math.sin(tilt), downSlope.z * Math.cos(tilt)]
  const ox = g.originM.xM
  const oz = -g.originM.yM
  // the torque tube sits midway between the edges about the axis, half the rise above a fixed row's
  // lower edge and at the clearance height on a tracker. A tracker's module plane stands off that
  // axis, so the edges are read about the axis and the modules are lifted off the tube below
  const { lowerM, upperM } = edgeHeightsAboutAxisM(array, degrees(orientation.tiltDeg))
  const hubY = (lowerM + upperM) / 2
  // the modules stand off the tube along their normal, east, up and south as the scene reads them.
  // The tube and the posts stay on the axis, so only the modules and the surface they tile move
  const planeM = panelsAboveAxisM(array)
  const normal: Corner = [
    downSlope.x * Math.sin(tilt),
    Math.cos(tilt),
    downSlope.z * Math.sin(tilt),
  ]
  const onPlane = (point: Corner): Corner =>
    planeM === 0
      ? point
      : [
          point[0] + planeM * normal[0],
          point[1] + planeM * normal[1],
          point[2] + planeM * normal[2],
        ]

  for (let row = 0; row < g.rowCount; row += 1) {
    const rowOffset = (row - (g.rowCount - 1) / 2) * g.pitchM
    const rx = ox + across.x * rowOffset
    const rz = oz + across.z * rowOffset
    torqueTubes.push([rx, hubY, rz])
    const corner = (alongM: number, slopeM: number): Corner => [
      rx + along.x * alongM + (slopeDir[0] as number) * slopeM,
      hubY + (slopeDir[1] as number) * slopeM,
      rz + along.z * alongM + (slopeDir[2] as number) * slopeM,
    ]
    const reachM = spanM / 2
    const halfM = g.collectorWidthM / 2
    collectors.push([
      onPlane(corner(-reachM, -halfM)),
      onPlane(corner(reachM, -halfM)),
      onPlane(corner(reachM, halfM)),
      onPlane(corner(-reachM, halfM)),
    ])
    const postCount = Math.max(2, Math.ceil(spanM / 6) + 1)
    for (let post = 0; post < postCount; post += 1) {
      const t = -spanM / 2 + (post * spanM) / (postCount - 1)
      posts.push([rx + along.x * t, hubY / 2, rz + along.z * t])
    }
    for (let column = 0; column < g.modulesPerRow; column += 1) {
      const alongOffset = (column - (g.modulesPerRow - 1) / 2) * columnStep
      for (let stack = 0; stack < stackCount; stack += 1) {
        const slope = (stack - (stackCount - 1) / 2) * slopeStep
        modules.push({
          key: `${row}-${column}-${stack}`,
          rowIndex: row,
          columnIndex: column,
          stackIndex: stack,
          position: onPlane([
            rx + along.x * alongOffset + downSlope.x * slope * Math.cos(tilt),
            hubY - slope * Math.sin(tilt),
            rz + along.z * alongOffset + downSlope.z * slope * Math.cos(tilt),
          ]),
        })
      }
    }
  }
  return {
    orientation,
    modules,
    stackCount,
    posts,
    postHeightM: hubY,
    postHeightsM: posts.map(() => hubY),
    torqueTubes,
    collectors,
    slopedAxis: null,
  }
}
