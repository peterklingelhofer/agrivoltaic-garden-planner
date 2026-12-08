import type { Extent2D, GridSpec, Polygon2D, Ring2D, Vec3M } from '../types/geo'
import { panelId } from '../types/ids'
import {
  type DerivedArrayMetrics,
  isSingleAxisTracker,
  type PanelPolygon,
  type PanelSnapshot,
  type PvArray,
  type RowGeometry,
  type TrackerConfig,
} from '../types/pv'
import type {
  Degrees,
  DegreesLatitude,
  EpochMillis,
  Fraction,
  KilowattsDc,
  Meters,
  Radians,
  SquareMeters,
} from '../types/units'
import {
  clamp,
  cosDeg,
  DEG_TO_RAD,
  normalizeDegrees,
  RAD_TO_DEG,
  radiansToDegrees,
  sinDeg,
} from './math'
import { nameplateAcKw } from './pv/inverter'

export const groundCoverRatio: (collectorWidthM: Meters, pitchM: Meters) => number = (
  collectorWidthM,
  pitchM,
) => collectorWidthM / pitchM

export const projectedGroundCoverRatio: (
  collectorWidthM: Meters,
  pitchM: Meters,
  tiltDeg: Degrees,
) => number = (collectorWidthM, pitchM, tiltDeg) => (collectorWidthM * cosDeg(tiltDeg)) / pitchM

const referenceTiltDeg = (tracker: TrackerConfig): Degrees => {
  switch (tracker.mode) {
    case 'fixed':
      return tracker.tiltDeg
    case 'single-axis-tilted':
      return tracker.axisTiltDeg
    default:
      return 0 as Degrees
  }
}

/** The steepest a row ever stands: a fixed row's own tilt, and a tracker's stop */
const steepestTiltDeg = (tracker: TrackerConfig): Degrees =>
  tracker.mode === 'fixed' ? tracker.tiltDeg : tracker.maxRotationDeg

export interface EdgeHeights {
  readonly lowerM: Meters
  readonly upperM: Meters
}

/**
 * How high a row's lower and upper edges stand at a tilt. A fixed row stands on its lower edge at
 * the clearance height and rises its whole slant width from there. Every tracking mode turns
 * about its torque tube, so for those the clearance height is the axis, and the two edges dip and
 * rise half the collector width about it
 */
export const edgeHeightsM: (
  array: Pick<PvArray, 'geometry' | 'tracker'>,
  tiltDeg: Degrees,
) => EdgeHeights = (array, tiltDeg) => {
  const { clearanceHeightM, collectorWidthM } = array.geometry
  const riseM = collectorWidthM * sinDeg(tiltDeg)
  return array.tracker.mode === 'fixed'
    ? { lowerM: clearanceHeightM, upperM: (clearanceHeightM + riseM) as Meters }
    : {
        lowerM: (clearanceHeightM - riseM / 2) as Meters,
        upperM: (clearanceHeightM + riseM / 2) as Meters,
      }
}

/** The lowest and the highest any part of a row ever reaches, posed at its steepest */
export const edgeReachM: (array: Pick<PvArray, 'geometry' | 'tracker'>) => EdgeHeights = (array) =>
  edgeHeightsM(array, steepestTiltDeg(array.tracker))

/**
 * The lowest the clearance height can be set before an edge goes underground. A fixed row stands
 * on its lower edge, so that is 0, and a tracker's axis has to stand as high as its lower edge
 * dips at the stop
 */
export const minClearanceHeightM: (array: Pick<PvArray, 'geometry' | 'tracker'>) => Meters = (
  array,
) => (array.geometry.clearanceHeightM - edgeReachM(array).lowerM) as Meters

/** How many modules stack up the slope, implied by collector width over module height */
export const moduleStackCount: (array: PvArray) => number = (array) =>
  Math.max(1, Math.round(array.geometry.collectorWidthM / array.module.heightM))

export const moduleCount: (array: PvArray) => number = (array) =>
  array.geometry.rowCount * array.geometry.modulesPerRow * moduleStackCount(array)

export const apertureAreaM2: (array: PvArray) => SquareMeters = (array) =>
  (moduleCount(array) * array.module.widthM * array.module.heightM) as SquareMeters

export const nameplateDcKw: (array: PvArray) => KilowattsDc = (array) =>
  ((moduleCount(array) * array.module.nameplateWp) / 1000) as KilowattsDc

export const derivedArrayMetrics: (array: PvArray) => DerivedArrayMetrics = (array) => {
  const { geometry, tracker } = array
  const tiltDeg = referenceTiltDeg(tracker)
  return {
    groundCoverRatio: groundCoverRatio(geometry.collectorWidthM, geometry.pitchM) as Fraction,
    projectedGroundCoverRatio: projectedGroundCoverRatio(
      geometry.collectorWidthM,
      geometry.pitchM,
      tiltDeg,
    ) as Fraction,
    maxHeightM: edgeReachM(array).upperM,
    nameplateDcKw: nameplateDcKw(array),
    nameplateAcKw: nameplateAcKw(nameplateDcKw(array)),
  }
}

export interface SurfaceOrientation {
  readonly tiltDeg: Degrees
  readonly surfaceAzimuthDeg: Degrees
  readonly rotationDeg: Degrees
}

/**
 * Single source of the tracker pose used by both the panel snapshot and the PV energy chain.
 * `latitudeDeg` is the site's. The crop-favoring schedule reads its solar time with it, and every
 * other mode ignores it
 */
export const surfaceOrientation: (
  array: PvArray,
  solarElevationDeg: Degrees,
  solarAzimuthDeg: Degrees,
  latitudeDeg: DegreesLatitude,
) => SurfaceOrientation = (array, solarElevationDeg, solarAzimuthDeg, latitudeDeg) => {
  const { geometry, tracker } = array
  const rotationDeg = trackerRotationDeg(array, solarElevationDeg, solarAzimuthDeg, latitudeDeg)
  const axisAzimuthDeg = isSingleAxisTracker(tracker)
    ? tracker.axisAzimuthDeg
    : geometry.rowAzimuthDeg
  return {
    rotationDeg,
    tiltDeg: Math.abs(rotationDeg) as Degrees,
    // every tracking mode here turns about an axis that runs ALONG the rows, so the face it
    // presents is perpendicular to that axis, on whichever side it has turned toward. Returning
    // `rowAzimuthDeg` itself for the dual-axis mode would aim the panel straight down its own
    // torque tube
    surfaceAzimuthDeg:
      tracker.mode === 'fixed'
        ? tracker.surfaceAzimuthDeg
        : (normalizeDegrees(axisAzimuthDeg + (rotationDeg >= 0 ? 90 : -90)) as Degrees),
  }
}

/**
 * The hour of the day in solar time, read off the sun's direction at a site: 12 where the sun
 * crosses the meridian, and 15 degrees of hour angle to the hour.
 *
 * The light bake poses trackers once per sun-direction bin, so the hour has to come from the
 * direction alone. With the sun at `s` in east, north and up, the hour angle is
 * `atan2(-s_E, s_U cos(lat) - s_N sin(lat))`, the one the elevation and azimuth were made from.
 * The answer runs from 0 to 24, solar midnight at both ends. `solar_time_hours` in
 * `crates/agv-sim/src/geometry.rs` is the Rust's half
 */
export const solarTimeHours = (
  elevationDeg: Degrees,
  azimuthDeg: Degrees,
  latitudeDeg: DegreesLatitude,
): number => {
  const east = cosDeg(elevationDeg) * sinDeg(azimuthDeg)
  const north = cosDeg(elevationDeg) * cosDeg(azimuthDeg)
  const up = sinDeg(elevationDeg)
  const hourAngleDeg =
    Math.atan2(-east, up * cosDeg(latitudeDeg) - north * sinDeg(latitudeDeg)) * RAD_TO_DEG
  return 12 + hourAngleDeg / 15
}

/**
 * The rotation about a single axis that faces the sun squarely, before backtracking and the stop
 */
const idealRotationDeg = (
  axisTiltDeg: Degrees,
  axisAzimuthDeg: Degrees,
  solarElevationDeg: Degrees,
  solarAzimuthDeg: Degrees,
): Degrees => {
  const zenithDeg = 90 - solarElevationDeg
  const deltaAzDeg = solarAzimuthDeg - axisAzimuthDeg
  const xp = sinDeg(zenithDeg) * sinDeg(deltaAzDeg)
  const zp =
    sinDeg(zenithDeg) * cosDeg(deltaAzDeg) * sinDeg(axisTiltDeg) +
    cosDeg(zenithDeg) * cosDeg(axisTiltDeg)
  return radiansToDegrees(Math.atan2(xp, zp)) as Degrees
}

/**
 * The single-axis pose from its ideal rotation: backtracking if it's on, then the stop. Both the
 * single-axis modes and the crop-favoring mode's tracking hours come through here
 */
const trackingRotationDeg = (
  geometry: RowGeometry,
  idealDeg: Degrees,
  maxRotationDeg: Degrees,
  backtracking: boolean,
): Degrees => {
  // backtracking turns the row back from the ideal until its shadow just clears the next row,
  // and the stop applies after it, the order pvlib's `tracking.singleaxis` uses. The profile
  // angle is folded above the horizon for a sun behind a tilted axis, as pvlib folds it
  const rotation = backtracking
    ? backtrackRotationDeg(
        idealDeg,
        geometry.pitchM,
        geometry.collectorWidthM,
        (Math.abs(90 - Math.abs(idealDeg)) * DEG_TO_RAD) as Radians,
      )
    : idealDeg
  return clamp(rotation, -maxRotationDeg, maxRotationDeg) as Degrees
}

/**
 * How far a row turns from level for a sun at this elevation and azimuth, at a site at
 * `latitudeDeg`, which only the crop-favoring schedule reads
 */
export const trackerRotationDeg: (
  array: PvArray,
  solarElevationDeg: Degrees,
  solarAzimuthDeg: Degrees,
  latitudeDeg: DegreesLatitude,
) => Degrees = (array, solarElevationDeg, solarAzimuthDeg, latitudeDeg) => {
  const { tracker } = array
  switch (tracker.mode) {
    case 'fixed':
      return tracker.tiltDeg
    case 'single-axis-horizontal-ns':
    case 'single-axis-tilted': {
      if (solarElevationDeg <= 0) return 0 as Degrees
      const ideal = idealRotationDeg(
        tracker.axisTiltDeg,
        tracker.axisAzimuthDeg,
        solarElevationDeg,
        solarAzimuthDeg,
      )
      return trackingRotationDeg(
        array.geometry,
        ideal,
        tracker.maxRotationDeg,
        tracker.backtracking,
      )
    }
    case 'dual-axis': {
      if (solarElevationDeg < tracker.minElevationDeg) return 0 as Degrees
      return Math.min(90 - solarElevationDeg, tracker.maxRotationDeg) as Degrees
    }
    case 'single-axis-crop-favoring': {
      if (solarElevationDeg <= 0) return 0 as Degrees
      // the axis is level, so its tilt is 0 whatever the tracker stores
      const ideal = idealRotationDeg(
        0 as Degrees,
        tracker.axisAzimuthDeg,
        solarElevationDeg,
        solarAzimuthDeg,
      )
      const hour = solarTimeHours(solarElevationDeg, solarAzimuthDeg, latitudeDeg)
      if (tracker.trackFromSolarHour <= hour && hour < tracker.trackUntilSolarHour) {
        return trackingRotationDeg(
          array.geometry,
          ideal,
          tracker.maxRotationDeg,
          tracker.backtracking,
        )
      }
      // edge-on: a quarter turn from the ideal, to whichever edge-on pose lies nearer level,
      // with no backtracking. Where the stop cuts it short the row holds the stop on the side
      // away from the sun. Zero counts on the positive side, through a comparison, because
      // `Math.sign` gives 0 at 0 and Rust's `signum` gives -1 at -0
      const side = ideal >= 0 ? 1 : -1
      return clamp(ideal - 90 * side, -tracker.maxRotationDeg, tracker.maxRotationDeg) as Degrees
    }
  }
}

export const backtrackRotationDeg: (
  trueRotationDeg: Degrees,
  pitchM: Meters,
  collectorWidthM: Meters,
  profileAngleRad: Radians,
) => Degrees = (trueRotationDeg, pitchM, collectorWidthM, profileAngleRad) => {
  // sin(psi) is the algebraically correct form here. cos(psi) looks plausible and is wrong
  const correctionRad = Math.acos(
    clamp((pitchM / collectorWidthM) * Math.sin(profileAngleRad), -1, 1),
  )
  return (trueRotationDeg - Math.sign(trueRotationDeg) * radiansToDegrees(correctionRad)) as Degrees
}

export const minimumPitchM: (
  collectorWidthM: Meters,
  tiltDeg: Degrees,
  minProfileAngleRad: Radians,
) => Meters = (collectorWidthM, tiltDeg, minProfileAngleRad) =>
  (collectorWidthM * (cosDeg(tiltDeg) + sinDeg(tiltDeg) / Math.tan(minProfileAngleRad))) as Meters

/** Every panel of every array, posed for one instant at a site at `latitudeDeg` */
export const panelSnapshot: (
  arrays: readonly PvArray[],
  utcMillis: EpochMillis,
  solarElevationDeg: Degrees,
  solarAzimuthDeg: Degrees,
  latitudeDeg: DegreesLatitude,
) => PanelSnapshot = (arrays, utcMillis, solarElevationDeg, solarAzimuthDeg, latitudeDeg) => {
  const panels: PanelPolygon[] = []
  for (const array of arrays) {
    const { geometry } = array
    const { tiltDeg, surfaceAzimuthDeg } = surfaceOrientation(
      array,
      solarElevationDeg,
      solarAzimuthDeg,
      latitudeDeg,
    )

    // `rowAzimuthDeg` is the direction the rows RUN. That's what the editor calls it ("Which
    // way the rows run"), what `arrayLayout` in `state/derive.ts` draws, and what a single-axis
    // tracker's torque tube lies along, which is why `ArrayPanel` seeds `axisAzimuthDeg` from it.
    //
    // `a` is therefore the along-row direction, which modules are laid end to end along, and `u`
    // is the across-row direction, which the rows step along one pitch at a time. Swap the two
    // and every panel edge faces the direction its own row steps: a tilted array gets zero width
    // across its pitch, its rows stand shoulder to shoulder, and the modules of one row overlap
    // each other threefold. Rows in that pose shade almost nothing, and the bake reports about
    // 23% more light under an array than reaches it
    const ax = sinDeg(geometry.rowAzimuthDeg)
    const ay = cosDeg(geometry.rowAzimuthDeg)
    const ux = cosDeg(geometry.rowAzimuthDeg)
    const uy = -sinDeg(geometry.rowAzimuthDeg)
    const fx = sinDeg(surfaceAzimuthDeg)
    const fy = cosDeg(surfaceAzimuthDeg)

    const halfSpanW = (geometry.collectorWidthM * cosDeg(tiltDeg)) / 2
    const moduleLengthM = geometry.rowLengthM / geometry.modulesPerRow
    const halfLen = moduleLengthM / 2
    const { lowerM: lowerZ, upperM: upperZ } = edgeHeightsM(array, tiltDeg)
    const normal = { x: fx * sinDeg(tiltDeg), y: fy * sinDeg(tiltDeg), z: cosDeg(tiltDeg) }

    for (let k = 0; k < geometry.rowCount; k += 1) {
      const rowOffset = (k - (geometry.rowCount - 1) / 2) * geometry.pitchM
      const rowCenterX = geometry.originM.xM + ux * rowOffset
      const rowCenterY = geometry.originM.yM + uy * rowOffset
      for (let j = 0; j < geometry.modulesPerRow; j += 1) {
        const colOffset = (j - (geometry.modulesPerRow - 1) / 2) * moduleLengthM
        const baseX = rowCenterX + ax * colOffset
        const baseY = rowCenterY + ay * colOffset
        const lowerX = baseX + fx * halfSpanW
        const lowerY = baseY + fy * halfSpanW
        const upperX = baseX - fx * halfSpanW
        const upperY = baseY - fy * halfSpanW
        const vertices: Vec3M[] = [
          {
            xM: (lowerX - ax * halfLen) as Meters,
            yM: (lowerY - ay * halfLen) as Meters,
            zM: lowerZ,
          },
          {
            xM: (lowerX + ax * halfLen) as Meters,
            yM: (lowerY + ay * halfLen) as Meters,
            zM: lowerZ,
          },
          {
            xM: (upperX + ax * halfLen) as Meters,
            yM: (upperY + ay * halfLen) as Meters,
            zM: upperZ,
          },
          {
            xM: (upperX - ax * halfLen) as Meters,
            yM: (upperY - ay * halfLen) as Meters,
            zM: upperZ,
          },
        ]
        panels.push({
          id: panelId(`${array.id}-r${k}-c${j}`),
          arrayId: array.id,
          rowIndex: k,
          columnIndex: j,
          corners: { vertices },
          normal,
          tiltDeg,
          surfaceAzimuthDeg,
          atUtcMillis: utcMillis,
        })
      }
    }
  }
  return { atUtcMillis: utcMillis, panels }
}

/**
 * The ground the light is computed over: the panels and beds plus a margin, united with the
 * plot's own outline. The plot joins without a margin, so the overlay drawn on it reaches every
 * edge of the plot and no further than the margin already went
 */
export const sceneExtent: (
  arrays: readonly PvArray[],
  beds: readonly Polygon2D[],
  marginM: Meters,
  plotRing?: Ring2D,
) => Extent2D = (arrays, beds, marginM, plotRing = []) => {
  let minX = Infinity
  let minY = Infinity
  let maxX = -Infinity
  let maxY = -Infinity
  const extend = (x: number, y: number): void => {
    minX = Math.min(minX, x)
    minY = Math.min(minY, y)
    maxX = Math.max(maxX, x)
    maxY = Math.max(maxY, y)
  }
  // posed with the sun straight below, where every tracker lies level, because level is a row's
  // widest footprint and an extent read at a real sun would move as the sun does. The scene has
  // no site, so the latitude is 0, which no pose with the sun down reads
  const snapshot = panelSnapshot(
    arrays,
    0 as EpochMillis,
    -90 as Degrees,
    0 as Degrees,
    0 as DegreesLatitude,
  )
  for (const panel of snapshot.panels)
    for (const vertex of panel.corners.vertices) extend(vertex.xM, vertex.yM)
  for (const bed of beds)
    for (const point of [...bed.exterior, ...bed.holes.flat()]) extend(point.xM, point.yM)
  if (!Number.isFinite(minX)) {
    minX = -marginM
    minY = -marginM
    maxX = marginM
    maxY = marginM
  } else {
    minX -= marginM
    minY -= marginM
    maxX += marginM
    maxY += marginM
  }
  for (const point of plotRing) extend(point.xM, point.yM)
  return {
    minXM: minX as Meters,
    minYM: minY as Meters,
    maxXM: maxX as Meters,
    maxYM: maxY as Meters,
  }
}

const GRID_CELL_CAP = 1024

export const gridForExtent: (extent: Extent2D, targetCellSizeM: Meters) => GridSpec = (
  extent,
  targetCellSizeM,
) => {
  const width = extent.maxXM - extent.minXM
  const height = extent.maxYM - extent.minYM
  const rawCols = Math.max(1, Math.ceil(width / targetCellSizeM))
  const rawRows = Math.max(1, Math.ceil(height / targetCellSizeM))
  const cellSizeM = (
    rawCols > GRID_CELL_CAP || rawRows > GRID_CELL_CAP
      ? Math.max(width, height) / GRID_CELL_CAP
      : targetCellSizeM
  ) as Meters
  const cols = Math.min(GRID_CELL_CAP, Math.max(1, Math.ceil(width / cellSizeM)))
  const rows = Math.min(GRID_CELL_CAP, Math.max(1, Math.ceil(height / cellSizeM)))
  return {
    extent: {
      minXM: extent.minXM,
      minYM: extent.minYM,
      maxXM: (extent.minXM + cols * cellSizeM) as Meters,
      maxYM: (extent.minYM + rows * cellSizeM) as Meters,
    },
    cellSizeM,
    cols,
    rows,
  }
}

/**
 * The way a fixed panel faces to see the sun's arc: south in the northern hemisphere, north in the
 * southern. The layout search builds every candidate facing this way, and a place that resolves
 * south of the equator turns the starting array to it
 */
export const equatorFacingAzimuth = (latitudeDeg: number): Degrees =>
  (latitudeDeg >= 0 ? 180 : 0) as Degrees
