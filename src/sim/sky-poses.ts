import type { PvArray } from '../types/pv'
import type { Degrees, DegreesLatitude } from '../types/units'
import type { SolarPositionSeries } from '../types/weather'
import { surfaceOrientation, trackerRotationDeg } from './geometry'
import { at, cosDeg, RAD_TO_DEG, sinDeg } from './math'

/**
 * The sun's elevation for the night pose: straight below, where every tracking mode lies level.
 * `sceneExtent` poses the widest footprint the same way
 */
export const NIGHT_ELEVATION_DEG = -90 as Degrees

/** How far from level a group's pose may stand and still stand for the night pose */
const LEVEL_TOLERANCE_DEG = 0.5

/** Under this, a tracking array's observed rotations are one rotation, and one interval holds them */
const SAME_ROTATION_DEG = 1e-9

/**
 * The sky hours that share one pose of the panels. Each group's sky is cast against the panels as
 * they stand for the group, so a tracking array's sky is no longer cast in a single pose
 */
export interface HourGroup {
  /** The hours it holds, ascending, as indices into the weather series. A night group holds none */
  readonly hours: readonly number[]
  /**
   * The hour whose sun poses the panels. Null for the night pose, and for a plot with no tracking
   * array, which has no pose to take
   */
  readonly poseHour: number | null
  /** Whether this group's passes also build the sky view factor, which one group carries */
  readonly carriesSkyViewFactor: boolean
}

/**
 * Groups a plot's sky hours by the pose its trackers take in them.
 *
 * Each tracking array's observed range of rotation is split into `poses` equal intervals, or fewer
 * under the cap below, and an hour's cell is the tuple of its interval indices, so every occupied
 * cell is a group and every hour is in exactly one. A group is posed at the hour whose rotations
 * lie nearest the mean of the group's, weighted by DHI, since the hour's sky holds that much light.
 * The beam does the same with its bins of sun direction. A plot with no tracking array has one
 * group holding every hour.
 *
 * A dual-axis array turns in azimuth as well as in tilt, so it adds a second index to the cell, the
 * way the panel faces, split into the same number of intervals as its tilt. The facing is read in
 * the half turn either side of the circular mean of the azimuths the panel takes while it tracks,
 * so a sun that passes north or south of the zenith doesn't split at 0 degrees, and while the
 * panel lies level, where its facing means nothing, it takes that mean. A plot with no dual-axis
 * array has the same cells as before
 *
 * The sky view factor is read with the panels at rest, which is the night pose. A group whose pose
 * stands within half a degree of it on every tracking array carries the factor, and a dual-axis
 * array counts as at rest only in an hour it lies level in. When no group does, a last group,
 * posed at night, holds no hour and carries the factor alone
 *
 * Each group costs a pass for every patch of the sky, and arrays that turn differently multiply
 * the cells: four arrays with axes at 45 degree steps make over 500 groups at 18 poses. So the
 * groups number at most `maxGroups`, the night group included. A plot that fits keeps its `poses`
 * intervals. When the groups pass the cap, every tracking array's range is split into fewer
 * intervals, one fewer at a time, and the first count whose groups fit is the one used. The number
 * of groups doesn't fall steadily with the intervals, so each count is tried in turn. One interval
 * makes at most two groups, one of every hour and the night group, so it always fits the least
 * `maxGroups`, which is 2
 *
 * @param hours the sky hours, as `skyHoursOf` lists them, ascending
 * @param sun the sun at each hour of the series, read at the moment its irradiance stands for
 * @param maxGroups the most groups to return, the night group included, at least 2. The default is
 *   no cap
 */
export const groupSkyHours = (
  arrays: readonly PvArray[],
  hours: ArrayLike<number>,
  sun: Pick<SolarPositionSeries, 'geometricElevationDeg' | 'azimuthDeg'>,
  dhiWM2: ArrayLike<number>,
  latitudeDeg: DegreesLatitude,
  poses: number,
  maxGroups = Number.POSITIVE_INFINITY,
): readonly HourGroup[] => {
  if (!Number.isInteger(poses) || poses < 1) {
    throw new RangeError(`the number of sky poses must be a positive integer, got ${String(poses)}`)
  }
  if (Number.isNaN(maxGroups) || maxGroups < 2) {
    throw new RangeError(
      `the most sky groups must be a number of at least 2, got ${String(maxGroups)}`,
    )
  }
  const held = Array.from(hours)
  const tracking = arrays.filter((array) => array.tracker.mode !== 'fixed')
  if (tracking.length === 0) return [{ hours: held, poseHour: null, carriesSkyViewFactor: true }]

  // each tracking array's rotation, then the facing of each dual-axis array, in every hour, hour by
  // hour. The rotation columns come first, so a plot with no dual-axis array has no other column
  const arrayCount = tracking.length
  const dual = tracking.flatMap((array, a) => (array.tracker.mode === 'dual-axis' ? [a] : []))
  const width = arrayCount + dual.length
  const rotation = new Float64Array(held.length * width)
  held.forEach((hour, k) => {
    tracking.forEach((array, a) => {
      rotation[k * width + a] = trackerRotationDeg(
        array,
        at(sun.geometricElevationDeg, hour) as Degrees,
        at(sun.azimuthDeg, hour) as Degrees,
        latitudeDeg,
      )
    })
  })
  dual.forEach((a, d) => {
    const array = tracking[a] as PvArray
    // the way the panel faces while it tracks, in the hours it stands tilted
    const facing = new Float64Array(held.length).fill(Number.NaN)
    let sine = 0
    let cosine = 0
    held.forEach((hour, k) => {
      if (at(rotation, k * width + a) <= 0) return
      const azimuth = surfaceOrientation(
        array,
        at(sun.geometricElevationDeg, hour) as Degrees,
        at(sun.azimuthDeg, hour) as Degrees,
        latitudeDeg,
      ).surfaceAzimuthDeg
      facing[k] = azimuth
      sine += sinDeg(azimuth)
      cosine += cosDeg(azimuth)
    })
    // read from the circular mean, in the half turn either side of it
    const center = Math.atan2(sine, cosine) * RAD_TO_DEG
    held.forEach((_hour, k) => {
      const azimuth = at(facing, k)
      rotation[k * width + arrayCount + d] = Number.isNaN(azimuth)
        ? 0
        : ((azimuth - center + 540) % 360) - 180
    })
  })

  const lowest = new Float64Array(width).fill(Number.POSITIVE_INFINITY)
  const highest = new Float64Array(width).fill(Number.NEGATIVE_INFINITY)
  for (let k = 0; k < held.length; k += 1) {
    for (let a = 0; a < width; a += 1) {
      lowest[a] = Math.min(at(lowest, a), at(rotation, k * width + a))
      highest[a] = Math.max(at(highest, a), at(rotation, k * width + a))
    }
  }
  const night = tracking.map((array) =>
    trackerRotationDeg(array, NIGHT_ELEVATION_DEG, 0 as Degrees, latitudeDeg),
  )

  // the groups when each tracking array's range is split into `intervals` equal intervals
  const groupsAt = (intervals: number): readonly HourGroup[] => {
    // a cell is a number in base `intervals` with a digit for each tracking array, held in a BigInt
    // since a double is exact only to 2^53, which 13 arrays at 18 intervals pass
    const radix = BigInt(intervals)
    const cellOf = (k: number): bigint => {
      let cell = 0n
      for (let a = 0; a < width; a += 1) {
        const span = at(highest, a) - at(lowest, a)
        const interval =
          span < SAME_ROTATION_DEG
            ? 0
            : Math.min(
                intervals - 1,
                Math.floor(((at(rotation, k * width + a) - at(lowest, a)) / span) * intervals),
              )
        cell = cell * radix + BigInt(interval)
      }
      return cell
    }
    const cells = new Map<bigint, number[]>()
    for (let k = 0; k < held.length; k += 1) {
      const cell = cellOf(k)
      const members = cells.get(cell)
      if (members === undefined) cells.set(cell, [k])
      else members.push(k)
    }

    const groups: { hours: number[]; poseHour: number; offNight: number; level: boolean }[] = []
    const ordered = [...cells.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    for (const [, members] of ordered) {
      let total = 0
      for (const k of members) total += Math.max(at(dhiWM2, held[k] ?? 0), 0)
      const mean = new Float64Array(width)
      for (const k of members) {
        const share = total > 0 ? Math.max(at(dhiWM2, held[k] ?? 0), 0) / total : 1 / members.length
        for (let a = 0; a < width; a += 1) {
          mean[a] = at(mean, a) + share * at(rotation, k * width + a)
        }
      }
      let nearest = members[0] ?? 0
      let nearestSquared = Number.POSITIVE_INFINITY
      for (const k of members) {
        let squared = 0
        for (let a = 0; a < width; a += 1) {
          squared += (at(rotation, k * width + a) - at(mean, a)) ** 2
        }
        if (squared < nearestSquared) {
          nearest = k
          nearestSquared = squared
        }
      }
      let offNight = 0
      let level = true
      // the panels at rest are every array's rotation of the night, and a facing has no rest
      for (let a = 0; a < arrayCount; a += 1) {
        const off = at(rotation, nearest * width + a) - (night[a] ?? 0)
        offNight += off * off
        if (Math.abs(off) > LEVEL_TOLERANCE_DEG) level = false
      }
      // a dual-axis panel faces the sun however little it tilts, so only an hour it rests in is level
      for (const a of dual) {
        if (at(rotation, nearest * width + a) > 0) level = false
      }
      groups.push({
        hours: members.map((k) => held[k] ?? 0),
        poseHour: held[nearest] ?? 0,
        offNight,
        level,
      })
    }

    // the level group nearest the night pose carries the sky view factor, and no group does twice
    let carrier = -1
    groups.forEach((group, index) => {
      if (
        group.level &&
        (carrier < 0 || group.offNight < (groups[carrier]?.offNight ?? Infinity))
      ) {
        carrier = index
      }
    })
    const result: HourGroup[] = groups.map((group, index) => ({
      hours: group.hours,
      poseHour: group.poseHour,
      carriesSkyViewFactor: index === carrier,
    }))
    if (carrier < 0) result.push({ hours: [], poseHour: null, carriesSkyViewFactor: true })
    return result
  }

  // each count from `poses` down is tried in turn, since the groups don't fall steadily with the
  // intervals, and one interval always fits
  for (let intervals = poses; intervals > 1; intervals -= 1) {
    const groups = groupsAt(intervals)
    if (groups.length <= maxGroups) return groups
  }
  return groupsAt(1)
}
