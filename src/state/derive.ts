import {
  derivedArrayMetrics,
  edgeHeightsM,
  minClearanceHeightM,
  trackerRotationDeg,
} from '../sim/geometry'
import { normalizeDegrees } from '../sim/math'
import { isSingleAxisTracker, type PvArray } from '../types/pv'
import { degrees, degreesLatitude, meters } from '../types/units'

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
 * with them and keeps its sense, the one of the two ways along the row it already ran. Both
 * senses occur: the layout search writes rows at 0 with the axis at the equator-facing 180, and
 * a tilted axis depends on which end is low. An axis that stood off its rows lands on them in
 * the nearer sense. The number field writes every keystroke (typing 160 passes through 1 and
 * 16), which is why the rule reads the previous array and can't be derived from the new one alone
 */
export const withAxisAlongRows = (array: PvArray, previous: PvArray | undefined): PvArray => {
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

export interface PanelOrientation {
  readonly tiltDeg: number
  readonly surfaceAzimuthDeg: number
  readonly rotationDeg: number
}

/** The pose the scene draws, for a sun at this elevation and azimuth at a site at `latitudeDeg` */
export const panelOrientation = (
  array: PvArray,
  elevationDeg: number,
  azimuthDeg: number,
  latitudeDeg: number,
): PanelOrientation => {
  const tracker = array.tracker
  const rotationDeg = trackerRotationDeg(
    array,
    degrees(elevationDeg),
    degrees(azimuthDeg),
    degreesLatitude(latitudeDeg),
  ) as number
  if (tracker.mode === 'fixed') {
    return {
      tiltDeg: tracker.tiltDeg,
      surfaceAzimuthDeg: tracker.surfaceAzimuthDeg,
      rotationDeg: tracker.tiltDeg,
    }
  }
  if (tracker.mode === 'dual-axis') {
    return { tiltDeg: rotationDeg, surfaceAzimuthDeg: azimuthDeg, rotationDeg }
  }
  return {
    tiltDeg: Math.abs(rotationDeg),
    surfaceAzimuthDeg: tracker.axisAzimuthDeg + (rotationDeg >= 0 ? 90 : -90),
    rotationDeg,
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
  /** How tall each post stands, from the ground up to the torque tube */
  readonly postHeightM: number
  readonly torqueTubes: readonly (readonly [number, number, number])[]
  /** One per row: the surface its modules tile, which a line of sight can pass through */
  readonly collectors: readonly Quad[]
}

export const arrayLayout = (
  array: PvArray,
  elevationDeg: number,
  azimuthDeg: number,
  latitudeDeg: number,
): ArrayLayout => {
  const orientation = panelOrientation(array, elevationDeg, azimuthDeg, latitudeDeg)
  const g = array.geometry
  const tilt = orientation.tiltDeg * DEG
  const axis = g.rowAzimuthDeg * DEG
  const slopeAz = orientation.surfaceAzimuthDeg * DEG
  const along = { x: Math.sin(axis), z: -Math.cos(axis) }
  const across = { x: Math.cos(axis), z: Math.sin(axis) }
  const downSlope = { x: Math.sin(slopeAz), z: -Math.cos(slopeAz) }
  const stackCount = Math.max(1, Math.round(g.collectorWidthM / array.module.heightM))
  const slopeStep = g.collectorWidthM / stackCount
  const spanM = Math.min(g.rowLengthM, g.modulesPerRow * array.module.widthM)
  const columnStep = g.modulesPerRow > 0 ? spanM / g.modulesPerRow : 0
  const modules: ModulePlacement[] = []
  const posts: (readonly [number, number, number])[] = []
  const torqueTubes: (readonly [number, number, number])[] = []
  const collectors: Quad[] = []
  // down the slope and into the ground by the tilt, the way a module's stack offset is laid
  const slopeDir = [downSlope.x * Math.cos(tilt), -Math.sin(tilt), downSlope.z * Math.cos(tilt)]
  const ox = g.originM.xM
  const oz = -g.originM.yM
  // the torque tube sits midway between the edges, half the rise above a fixed row's lower edge
  // and at the clearance height on a tracker
  const { lowerM, upperM } = edgeHeightsM(array, degrees(orientation.tiltDeg))
  const hubY = (lowerM + upperM) / 2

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
      corner(-reachM, -halfM),
      corner(reachM, -halfM),
      corner(reachM, halfM),
      corner(-reachM, halfM),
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
          position: [
            rx + along.x * alongOffset + downSlope.x * slope * Math.cos(tilt),
            hubY - slope * Math.sin(tilt),
            rz + along.z * alongOffset + downSlope.z * slope * Math.cos(tilt),
          ],
        })
      }
    }
  }
  return { orientation, modules, stackCount, posts, postHeightM: hubY, torqueTubes, collectors }
}
