import type { Extent2D, GridSpec, Polygon2D, Ring2D, UnitVec3, Vec3M } from '../types/geo'
import { panelId } from '../types/ids'
import {
  type DerivedArrayMetrics,
  isSingleAxisTracker,
  type PanelPolygon,
  type PanelSnapshot,
  type PvArray,
  type RowGeometry,
  type SingleAxisTracking,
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

/**
 * The tilt across the rows that the projected ground cover ratio reads: a fixed row's own. Every
 * tracker rests level across its rows, a sloped axis included, since its slope runs along them
 */
const referenceTiltDeg = (tracker: TrackerConfig): Degrees =>
  tracker.mode === 'fixed' ? tracker.tiltDeg : (0 as Degrees)

/** The steepest a row ever stands: a fixed row's own tilt, and a tracker's stop */
const steepestTiltDeg = (tracker: TrackerConfig): Degrees =>
  tracker.mode === 'fixed' ? tracker.tiltDeg : tracker.maxRotationDeg

/**
 * How steeply a single-axis tracker's torque tube slopes along its row, from horizontal. Only the
 * two single-axis modes carry a slope: the crop-favoring mode's axis is level, and so is every
 * other mode's. The rotation already reads this slope for both single-axis modes
 */
const axisSlopeDeg = (tracker: TrackerConfig): Degrees =>
  tracker.mode === 'single-axis-horizontal-ns' || tracker.mode === 'single-axis-tilted'
    ? tracker.axisTiltDeg
    : (0 as Degrees)

/**
 * How much higher a sloped axis stands at its high end than at its low end, which stands at the
 * clearance height: the row's length along the axis times the sine of the axis tilt. Zero for a
 * level axis and for every mode with no axis to slope
 */
export const axisClimbM: (array: Pick<PvArray, 'geometry' | 'tracker'>) => Meters = (array) => {
  const slopeDeg = axisSlopeDeg(array.tracker)
  return (slopeDeg === 0 ? 0 : array.geometry.rowLengthM * Math.abs(sinDeg(slopeDeg))) as Meters
}

/**
 * How far a single-axis tracker's module plane stands above its rotation axis when nobody has set
 * it, by how many modules stack up the slope. Neither of Arctech's datasheets prints the height.
 * The dimensions on SkyLine II's side view work out to 0.102 m for one module high and those on
 * SkySmart II's to 0.195 m for two high, which this rounds to 0.1 m and to 0.2 m for two or more.
 * `crates/agv-sim/src/geometry.rs` carries the same two
 */
export const PANELS_ABOVE_AXIS_ONE_HIGH_M = 0.1 as Meters
export const PANELS_ABOVE_AXIS_STACKED_M = 0.2 as Meters

/**
 * The default for a stack `stackCount` modules deep. The layout search reads it for a tracker
 * bank it's still fitting under a height limit, before any array exists to ask
 */
export const defaultPanelsAboveAxisM = (stackCount: number): Meters =>
  stackCount === 1 ? PANELS_ABOVE_AXIS_ONE_HIGH_M : PANELS_ABOVE_AXIS_STACKED_M

/**
 * How far a row's module plane stands above its axis, along the plane's normal, so it turns with
 * the panels. A single-axis tracker reads the figure it stores, or the default for its module stack
 * where it stores none. A fixed row has no axis and a dual-axis column turns about its own center,
 * so both read 0. Every reader of the offset goes through here, and `agv-web` sends the resolved
 * value across the wasm boundary
 */
export const panelsAboveAxisM: (array: Pick<PvArray, 'geometry' | 'tracker' | 'module'>) => Meters =
  (array) => {
    const { tracker } = array
    if (!isSingleAxisTracker(tracker)) return 0 as Meters
    return tracker.panelsAboveAxisM ?? defaultPanelsAboveAxisM(moduleStackCount(array))
  }

/**
 * How far above its axis the middle of a tracker's module plane stands at a turn of `tiltDeg`: the
 * offset along the plane's normal, whose upward part is the cosine of the turn and, on a sloped
 * axis, of the axis tilt as well. Exactly 0 where the plane stands on its axis, which keeps the
 * heights below the same bits as before the offset existed
 */
const planeLiftM = (array: Pick<PvArray, 'geometry' | 'tracker' | 'module'>, tiltDeg: Degrees) => {
  const planeM = panelsAboveAxisM(array)
  return planeM === 0 ? 0 : planeM * cosDeg(tiltDeg) * cosDeg(axisSlopeDeg(array.tracker))
}

export interface EdgeHeights {
  readonly lowerM: Meters
  readonly upperM: Meters
}

/**
 * How high a row's lower and upper edges stand at a tilt about its axis, where the axis stands at
 * the clearance height. A tracker's module plane may stand above that axis, and `edgeHeightsM`
 * adds that. The torque tube and the posts stand on the axis, so the picture reads this one.
 *
 * `tiltDeg` is a fixed row's own tilt and a tracker's rotation from level. A fixed row stands on
 * its lower edge at the clearance height and rises its whole slant width from there. Every
 * tracking mode turns about its torque tube, so for those the clearance height is the axis, and
 * the two edges dip and rise half the collector width about it. On a sloped axis that's the
 * axis's low end, and a turn lifts each edge by cos(axis tilt) of what the same turn lifts it
 * about a level axis, since the turn is about the axis and the axis leans
 */
export const edgeHeightsAboutAxisM: (
  array: Pick<PvArray, 'geometry' | 'tracker'>,
  tiltDeg: Degrees,
) => EdgeHeights = (array, tiltDeg) => {
  const { clearanceHeightM, collectorWidthM } = array.geometry
  const riseM = collectorWidthM * sinDeg(tiltDeg) * cosDeg(axisSlopeDeg(array.tracker))
  return array.tracker.mode === 'fixed'
    ? { lowerM: clearanceHeightM, upperM: (clearanceHeightM + riseM) as Meters }
    : {
        lowerM: (clearanceHeightM - riseM / 2) as Meters,
        upperM: (clearanceHeightM + riseM / 2) as Meters,
      }
}

/**
 * How high a row's lower and upper edges stand at a tilt, which is where the module plane has
 * them. A single-axis tracker's plane stands `panelsAboveAxisM` above the axis along its normal, so
 * both edges stand that offset's upward part higher than they do about the axis
 * (`edgeHeightsAboutAxisM`). Every other mode has its edges about the axis
 */
export const edgeHeightsM: (
  array: Pick<PvArray, 'geometry' | 'tracker' | 'module'>,
  tiltDeg: Degrees,
) => EdgeHeights = (array, tiltDeg) => {
  const about = edgeHeightsAboutAxisM(array, tiltDeg)
  const liftM = planeLiftM(array, tiltDeg)
  return liftM === 0
    ? about
    : { lowerM: (about.lowerM + liftM) as Meters, upperM: (about.upperM + liftM) as Meters }
}

/**
 * The lowest and the highest any part of a row ever reaches, posed at its steepest. A sloped axis
 * dips at its low end and reaches highest at its high end, its whole climb above it. A tracker's
 * module plane stands above its axis in every pose, so both reaches are read off the lifted plane
 * at the stop, either way: the lowest edge dips less than the axis alone puts it, and the highest
 * stands higher. The lower edge is lowest at the stop for any stop up to 90 degrees. The upper
 * edge peaks a little before the stop where the stop passes the arctangent of half the collector
 * width over the height of the plane, 83.5 degrees at 3.524 m and 0.2 m, and there this reads the
 * pose at the stop, up to 11 mm under the peak at a 90 degree stop
 */
export const edgeReachM: (array: Pick<PvArray, 'geometry' | 'tracker' | 'module'>) => EdgeHeights =
  (array) => {
    const { lowerM, upperM } = edgeHeightsM(array, steepestTiltDeg(array.tracker))
    return { lowerM, upperM: (upperM + axisClimbM(array)) as Meters }
  }

/**
 * The lowest the clearance height can be set before an edge goes underground. A fixed row stands
 * on its lower edge, so that is 0, and a tracker's axis has to stand as high as its lower edge
 * dips at the stop. That edge dips less where the module plane stands above the axis, and the axis
 * itself never stands below the ground, so the floor stops at 0
 */
export const minClearanceHeightM: (
  array: Pick<PvArray, 'geometry' | 'tracker' | 'module'>,
) => Meters = (array) =>
  Math.max(0, array.geometry.clearanceHeightM - edgeReachM(array).lowerM) as Meters

/** How many modules stack up the slope, implied by collector width over module height */
export const moduleStackCount: (array: Pick<PvArray, 'geometry' | 'module'>) => number = (array) =>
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
 * The frame a single-axis row turns in, in east, north and up, as pvlib 0.16.1's `_unit_normal`
 * builds it for `calc_surface_orientation`: the rotation `Rz(-axis azimuth) Rx(-axis tilt)
 * Ry(rotation)` applied to the panel's own axes. `axisFrame` in `crates/agv-sim/src/geometry.rs` is
 * the Rust's half.
 *
 * At a positive axis tilt the axis points toward the axis azimuth and descends toward it, so its
 * low end is the end that way, and a negative tilt climbs toward it instead. A positive rotation
 * turns the face toward the axis azimuth plus 90 degrees
 */
export interface AxisFrame {
  /** The axis, a unit vector */
  readonly along: readonly [number, number, number]
  /**
   * The panel's slope, a unit vector across the axis that runs from the panel's upper edge to its
   * lower one for a positive rotation and the other way for a negative one
   */
  readonly across: readonly [number, number, number]
  /** The panel's unit normal */
  readonly normal: readonly [number, number, number]
}

export const axisFrame = (
  axisTiltDeg: Degrees,
  axisAzimuthDeg: Degrees,
  rotationDeg: Degrees,
): AxisFrame => {
  const [sinTilt, cosTilt] = [sinDeg(axisTiltDeg), cosDeg(axisTiltDeg)]
  const [sinAz, cosAz] = [sinDeg(axisAzimuthDeg), cosDeg(axisAzimuthDeg)]
  const [sinTurn, cosTurn] = [sinDeg(rotationDeg), cosDeg(rotationDeg)]
  return {
    along: [sinAz * cosTilt, cosAz * cosTilt, -sinTilt],
    across: [
      cosTurn * cosAz - sinTurn * sinTilt * sinAz,
      -cosTurn * sinAz - sinTurn * sinTilt * cosAz,
      -sinTurn * cosTilt,
    ],
    normal: [
      sinTurn * cosAz + cosTurn * sinTilt * sinAz,
      -sinTurn * sinAz + cosTurn * sinTilt * cosAz,
      cosTurn * cosTilt,
    ],
  }
}

/** A single-axis tracker whose axis slopes, or null for every level axis and every other mode */
export const slopedAxisOf = (tracker: TrackerConfig): SingleAxisTracking | null =>
  (tracker.mode === 'single-axis-horizontal-ns' || tracker.mode === 'single-axis-tilted') &&
  tracker.axisTiltDeg !== 0
    ? tracker
    : null

/**
 * Single source of the tracker pose used by both the panel snapshot and the PV energy chain.
 *
 * A single-axis row on a sloped axis stands at pvlib's `calc_surface_orientation`: the slope tilts
 * the face as well as the turn does, and swings its azimuth off the square to the axis. A
 * dual-axis panel faces the sun while it tracks, and rests level facing across the rows below its
 * lowest elevation.
 *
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
  const sloped = slopedAxisOf(tracker)
  if (sloped !== null) {
    const [east, north, up] = axisFrame(
      sloped.axisTiltDeg,
      sloped.axisAzimuthDeg,
      rotationDeg,
    ).normal
    return {
      rotationDeg,
      tiltDeg: (Math.atan2(Math.sqrt(east * east + north * north), up) * RAD_TO_DEG) as Degrees,
      surfaceAzimuthDeg: normalizeDegrees(Math.atan2(east, north) * RAD_TO_DEG) as Degrees,
    }
  }
  const axisAzimuthDeg = isSingleAxisTracker(tracker)
    ? tracker.axisAzimuthDeg
    : geometry.rowAzimuthDeg
  return {
    rotationDeg,
    tiltDeg: Math.abs(rotationDeg) as Degrees,
    // every tracking mode here turns about an axis that runs ALONG the rows, so the face it
    // presents is perpendicular to that axis, on whichever side it has turned toward. Returning
    // `rowAzimuthDeg` itself for the dual-axis mode would aim the panel straight down its own
    // torque tube. A dual-axis panel faces the sun while it tracks. Below its lowest elevation it
    // lies level, and a level panel's azimuth is the one square to the rows
    surfaceAzimuthDeg:
      tracker.mode === 'fixed'
        ? tracker.surfaceAzimuthDeg
        : tracker.mode === 'dual-axis' && solarElevationDeg >= tracker.minElevationDeg
          ? (normalizeDegrees(solarAzimuthDeg) as Degrees)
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

/**
 * The panels of a dual-axis array, posed. Each module column turns about its own center, which
 * stands on the row line at the clearance height, so the column's horizontal edge runs square to
 * the way it faces and its slope runs the collector width down toward the sun. The columns keep
 * their spacing along the row whatever their turn, so two neighbors overlap in plan where the
 * collector is wider than the columns are spaced. `push_dual_axis_panels` in
 * `crates/agv-sim/src/geometry.rs` is the Rust's half
 */
const dualAxisPanels = (
  array: PvArray,
  pose: SurfaceOrientation,
  utcMillis: EpochMillis,
): PanelPolygon[] => {
  const { geometry } = array
  const { tiltDeg, surfaceAzimuthDeg } = pose
  // `a` is the direction the columns are laid along and `u` the direction the rows step along, as
  // in the other modes
  const ax = sinDeg(geometry.rowAzimuthDeg)
  const ay = cosDeg(geometry.rowAzimuthDeg)
  const ux = cosDeg(geometry.rowAzimuthDeg)
  const uy = -sinDeg(geometry.rowAzimuthDeg)
  // the way the column faces, and its horizontal edge, a quarter turn counterclockwise from it,
  // which keeps the corners' winding up
  const fx = sinDeg(surfaceAzimuthDeg)
  const fy = cosDeg(surfaceAzimuthDeg)
  const ex = -fy
  const ey = fx

  const halfSpanW = (geometry.collectorWidthM * cosDeg(tiltDeg)) / 2
  const moduleLengthM = geometry.rowLengthM / geometry.modulesPerRow
  const halfLen = moduleLengthM / 2
  const { lowerM: lowerZ, upperM: upperZ } = edgeHeightsM(array, tiltDeg)
  const normal = { x: fx * sinDeg(tiltDeg), y: fy * sinDeg(tiltDeg), z: cosDeg(tiltDeg) }

  const panels: PanelPolygon[] = []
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
          xM: (lowerX - ex * halfLen) as Meters,
          yM: (lowerY - ey * halfLen) as Meters,
          zM: lowerZ,
        },
        {
          xM: (lowerX + ex * halfLen) as Meters,
          yM: (lowerY + ey * halfLen) as Meters,
          zM: lowerZ,
        },
        {
          xM: (upperX + ex * halfLen) as Meters,
          yM: (upperY + ey * halfLen) as Meters,
          zM: upperZ,
        },
        {
          xM: (upperX - ex * halfLen) as Meters,
          yM: (upperY - ey * halfLen) as Meters,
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
  return panels
}

/**
 * The panels of a single-axis array on a sloped axis, posed. The modules lie end to end along the
 * axis, `rowLengthM / modulesPerRow` each, so a row's plan length is its length times the cosine
 * of the axis tilt, centered where the row's center is. The axis's low end stands at the clearance
 * height and its high end climbs `axisClimbM` above it. Each panel is the rectangle the axis and
 * the frame's slope span, so its plane's normal is the pose's, and the plane stands
 * `panelsAboveAxisM` off the axis along that normal. `push_sloped_axis_panels` in
 * `crates/agv-sim/src/geometry.rs` is the Rust's half
 */
const slopedAxisPanels = (
  array: PvArray,
  pose: SurfaceOrientation,
  tracker: SingleAxisTracking,
  utcMillis: EpochMillis,
): PanelPolygon[] => {
  const { geometry } = array
  const frame = axisFrame(tracker.axisTiltDeg, tracker.axisAzimuthDeg, pose.rotationDeg)
  // the rows step across the rows' own direction, as in the other modes
  const ux = cosDeg(geometry.rowAzimuthDeg)
  const uy = -sinDeg(geometry.rowAzimuthDeg)
  const moduleLengthM = geometry.rowLengthM / geometry.modulesPerRow
  const halfLen = moduleLengthM / 2
  const halfSpanW = geometry.collectorWidthM / 2
  // the axis's height at its middle: its low end is at the clearance height
  const middleZ = geometry.clearanceHeightM + axisClimbM(array) / 2
  // the lower edge is the one the slope runs down to, and the corners start on it with the axis
  // taken the way that keeps their winding up
  const side = pose.rotationDeg >= 0 ? 1 : -1
  const normal = { x: frame.normal[0], y: frame.normal[1], z: frame.normal[2] }
  const planeM = panelsAboveAxisM(array)

  const panels: PanelPolygon[] = []
  for (let k = 0; k < geometry.rowCount; k += 1) {
    const rowOffset = (k - (geometry.rowCount - 1) / 2) * geometry.pitchM
    const rowCenterX = geometry.originM.xM + ux * rowOffset
    const rowCenterY = geometry.originM.yM + uy * rowOffset
    for (let j = 0; j < geometry.modulesPerRow; j += 1) {
      // how far along the axis, toward its azimuth, this module's middle is
      const alongM = (j - (geometry.modulesPerRow - 1) / 2) * moduleLengthM
      const onAxis = [
        rowCenterX + frame.along[0] * alongM,
        rowCenterY + frame.along[1] * alongM,
        middleZ + frame.along[2] * alongM,
      ] as const
      // the plane's middle stands off the axis along the normal. Left alone where the offset is 0,
      // so those corners keep the bits they had before it existed
      const pivot =
        planeM === 0
          ? onAxis
          : ([
              onAxis[0] + planeM * normal.x,
              onAxis[1] + planeM * normal.y,
              onAxis[2] + planeM * normal.z,
            ] as const)
      const corner = (acrossM: number, lengthwiseM: number): Vec3M => ({
        xM: (pivot[0] + frame.across[0] * acrossM + frame.along[0] * lengthwiseM) as Meters,
        yM: (pivot[1] + frame.across[1] * acrossM + frame.along[1] * lengthwiseM) as Meters,
        zM: (pivot[2] + frame.across[2] * acrossM + frame.along[2] * lengthwiseM) as Meters,
      })
      const lower = side * halfSpanW
      const upper = -side * halfSpanW
      const reach = side * halfLen
      panels.push({
        id: panelId(`${array.id}-r${k}-c${j}`),
        arrayId: array.id,
        rowIndex: k,
        columnIndex: j,
        corners: {
          vertices: [
            corner(lower, -reach),
            corner(lower, reach),
            corner(upper, reach),
            corner(upper, -reach),
          ],
        },
        normal,
        tiltDeg: pose.tiltDeg,
        surfaceAzimuthDeg: pose.surfaceAzimuthDeg,
        atUtcMillis: utcMillis,
      })
    }
  }
  return panels
}

/**
 * The unit normal of the plane a level row's quads lie in, on its upper side. A quad spans the row's
 * direction and the panels' slope, so its plane faces square to the row. Panels that face that way
 * have the pose's own normal, and where a fixed row's panels face any other way the plane stands
 * steeper than their tilt. `level_row_normal` in `crates/agv-sim/src/geometry.rs` is the Rust's half
 */
const levelRowNormal = (
  rowAzimuthDeg: Degrees,
  tiltDeg: Degrees,
  surfaceAzimuthDeg: Degrees,
): UnitVec3 => {
  // how much of the facing is straight across the row, 1 or -1 where it all is
  const across = sinDeg(surfaceAzimuthDeg - rowAzimuthDeg)
  const level = across < 0 ? -sinDeg(tiltDeg) : sinDeg(tiltDeg)
  const up = Math.abs(across) * cosDeg(tiltDeg)
  const length = Math.hypot(level, up)
  // a flat quad whose row runs along its facing has no width, and lies level all the same
  if (length === 0) return { x: 0, y: 0, z: 1 }
  return {
    x: (cosDeg(rowAzimuthDeg) * level) / length,
    y: (-sinDeg(rowAzimuthDeg) * level) / length,
    z: up / length,
  }
}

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
    const pose = surfaceOrientation(array, solarElevationDeg, solarAzimuthDeg, latitudeDeg)
    if (array.tracker.mode === 'dual-axis') {
      panels.push(...dualAxisPanels(array, pose, utcMillis))
      continue
    }
    const sloped = slopedAxisOf(array.tracker)
    if (sloped !== null) {
      panels.push(...slopedAxisPanels(array, pose, sloped, utcMillis))
      continue
    }
    const { tiltDeg, surfaceAzimuthDeg } = pose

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
    // the edge heights already carry the plane's lift, the upward part of its offset along the
    // normal, so only the sideways part of that offset is added to the corners below
    const { lowerM: lowerZ, upperM: upperZ } = edgeHeightsM(array, tiltDeg)
    const planeM = panelsAboveAxisM(array)
    const sideX = planeM * (fx * sinDeg(tiltDeg))
    const sideY = planeM * (fy * sinDeg(tiltDeg))
    const normal = levelRowNormal(geometry.rowAzimuthDeg, tiltDeg, surfaceAzimuthDeg)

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
        const corners: Vec3M[] = [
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
        // left alone where the offset is 0, so those corners keep the bits they had before it
        const vertices =
          planeM === 0
            ? corners
            : corners.map((corner) => ({
                xM: (corner.xM + sideX) as Meters,
                yM: (corner.yM + sideY) as Meters,
                zM: corner.zM,
              }))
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

// the most cells a side of the ground grid
export const GRID_CELL_CAP = 1024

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
