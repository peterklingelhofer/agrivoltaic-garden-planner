import { describe, expect, it } from 'bun:test'
import type { PvArray, TrackerConfig } from '../types/pv'
import type { Degrees, DegreesLatitude } from '../types/units'
import { surfaceOrientation, trackerRotationDeg } from './geometry'
import { at } from './math'
import { groupSkyHours, NIGHT_ELEVATION_DEG } from './sky-poses'
import { skyHoursOf } from './skydome'
import { irradianceInstants, solarPositionSeries } from './solar'
import { buildArray, OBSERVER } from './testkit'

const HOURS = 8760
const LATITUDE = OBSERVER.location.latitudeDeg as DegreesLatitude

// a year of hours stamped at :30, and a DHI that follows the sun's height, so the hours that carry
// sky light are the ones the sun is up in and the weights are a clear day's
const utcMillis = Float64Array.from(
  { length: HOURS },
  (_unused, i) => Date.UTC(2021, 0, 1) + i * 3_600_000,
)
const sun = solarPositionSeries(
  irradianceInstants({ utcMillis, irradianceOffsetMs: 1_800_000 }),
  OBSERVER,
  'nrel-spa',
)
const dhiWM2 = Float32Array.from(sun.apparentElevationDeg, (elevation) =>
  Math.max(0, 120 * Math.sin((elevation * Math.PI) / 180)),
)
const counted = skyHoursOf({ utcMillis, dhiWM2 }, sun)

const arrayWith = (tracker: TrackerConfig): PvArray => ({ ...buildArray(3, 1, 0), tracker })
const FOLLOWING: TrackerConfig = {
  mode: 'single-axis-horizontal-ns',
  axisTiltDeg: 0 as Degrees,
  axisAzimuthDeg: 180 as Degrees,
  maxRotationDeg: 60 as Degrees,
  backtracking: true,
}
const ALL_DAY: TrackerConfig = {
  mode: 'single-axis-crop-favoring',
  axisTiltDeg: 0 as Degrees,
  axisAzimuthDeg: 180 as Degrees,
  maxRotationDeg: 60 as Degrees,
  backtracking: true,
  trackFromSolarHour: 12,
  trackUntilSolarHour: 12,
}
const FIXED: TrackerConfig = {
  mode: 'fixed',
  tiltDeg: 25 as Degrees,
  surfaceAzimuthDeg: 180 as Degrees,
}
const DUAL: TrackerConfig = {
  mode: 'dual-axis',
  maxRotationDeg: 60 as Degrees,
  minElevationDeg: 5 as Degrees,
}

const groupsOf = (arrays: readonly PvArray[], poses: number, maxGroups?: number) =>
  groupSkyHours(arrays, counted, sun, dhiWM2, LATITUDE, poses, maxGroups)
const rotationAt = (array: PvArray, hour: number): number =>
  trackerRotationDeg(
    array,
    at(sun.geometricElevationDeg, hour) as Degrees,
    at(sun.azimuthDeg, hour) as Degrees,
    LATITUDE,
  )
const holding = <T extends { readonly hours: readonly number[] }>(groups: readonly T[]) =>
  groups.filter((group) => group.hours.length > 0)
const placedHours = (groups: ReturnType<typeof groupsOf>) =>
  groups.flatMap((group) => [...group.hours]).sort((a, b) => a - b)

describe('groupSkyHours', () => {
  it('has hours to group, the same ones accumulatePatches sums', () => {
    // a sun above the horizon and some diffuse, which is most of the daylight in a year
    expect(counted.length).toBeGreaterThan(4000)
    expect(counted.length).toBeLessThan(4600)
    expect(
      counted.every((hour) => at(dhiWM2, hour) > 0 && at(sun.apparentElevationDeg, hour) > 0),
    ).toBe(true)
  })

  it.each([1, 3, 5, 9])('puts every sky hour in exactly one group at %i poses', (poses) => {
    for (const trackers of [
      [FOLLOWING],
      [ALL_DAY],
      [FOLLOWING, ALL_DAY],
      [DUAL],
      [DUAL, FOLLOWING],
    ]) {
      const groups = groupsOf(trackers.map(arrayWith), poses)
      const placed = groups.flatMap((group) => [...group.hours]).sort((a, b) => a - b)
      expect(placed).toEqual([...counted])
      // each group lists its hours in order, as the weights sum them
      for (const group of groups)
        expect(group.hours).toEqual([...group.hours].sort((a, b) => a - b))
    }
  })

  it('gives one pose one group of hours', () => {
    expect(holding(groupsOf([arrayWith(FOLLOWING)], 1))).toHaveLength(1)
    expect(holding(groupsOf([arrayWith(ALL_DAY)], 1))).toHaveLength(1)
  })

  it('gives a plot of fixed rows one group, holding every hour and the sky view factor', () => {
    for (const poses of [1, 9]) {
      const groups = groupsOf([arrayWith(FIXED), arrayWith(FIXED)], poses)
      expect(groups).toHaveLength(1)
      expect(groups[0]?.hours).toEqual([...counted])
      expect(groups[0]?.poseHour).toBeNull()
      expect(groups[0]?.carriesSkyViewFactor).toBe(true)
    }
    expect(groupsOf([], 5)).toHaveLength(1)
  })

  it("splits a tracking array's observed rotations into equal intervals, one group in each", () => {
    const array = arrayWith(FOLLOWING)
    const rotations = [...counted].map((hour) => rotationAt(array, hour))
    const lowest = Math.min(...rotations)
    const width = (Math.max(...rotations) - lowest) / 5
    const groups = holding(groupsOf([array], 5))
    expect(groups.length).toBeGreaterThan(1)
    expect(groups.length).toBeLessThanOrEqual(5)
    const intervals = groups.map((group) => {
      const own = group.hours.map((hour) => rotationAt(array, hour))
      const first = Math.min(5 - 1, Math.floor((Math.min(...own) - lowest) / width))
      // every hour of a group falls in one interval, and no two groups share one
      for (const rotation of own) {
        expect(Math.min(5 - 1, Math.floor((rotation - lowest) / width))).toBe(first)
      }
      return first
    })
    expect(new Set(intervals).size).toBe(groups.length)
    expect(intervals).toEqual([...intervals].sort((a, b) => a - b))
  })

  it('poses a group at the hour whose rotation lies nearest the DHI-weighted mean of its own', () => {
    const array = arrayWith(FOLLOWING)
    for (const group of holding(groupsOf([array], 5))) {
      let weight = 0
      let weighted = 0
      for (const hour of group.hours) {
        weight += at(dhiWM2, hour)
        weighted += at(dhiWM2, hour) * rotationAt(array, hour)
      }
      const mean = weighted / weight
      const poseHour = group.poseHour as number
      expect(group.hours).toContain(poseHour)
      const off = (hour: number) => Math.abs(rotationAt(array, hour) - mean)
      for (const hour of group.hours) expect(off(poseHour)).toBeLessThanOrEqual(off(hour))
    }
  })

  it('reads the pose of every tracking array at once, and none of the fixed ones', () => {
    const together = holding(
      groupsOf([arrayWith(FIXED), arrayWith(FOLLOWING), arrayWith(ALL_DAY)], 3),
    )
    const alone = holding(groupsOf([arrayWith(FOLLOWING), arrayWith(ALL_DAY)], 3))
    expect(together.map((group) => group.hours)).toEqual(alone.map((group) => group.hours))
    // two arrays that turn differently make a cell of each pair of intervals they occupy
    expect(alone.length).toBeGreaterThan(3)
    expect(alone.length).toBeLessThanOrEqual(3 * 3)
  })

  it('keeps every hour of a group within one interval of every tracking array, past 13 arrays at 18 poses', () => {
    // an array's interval is one base-18 digit of the cell key, and 13 digits pass the 2^53 a double
    // holds exactly, so a double would round this plot's key: hours in different poses must still
    // be told apart
    const poses = 18
    const arrays = [
      ...Array.from({ length: 12 }, () => arrayWith(FOLLOWING)),
      arrayWith({ ...FOLLOWING, axisAzimuthDeg: 170 as Degrees }),
      arrayWith({ ...FOLLOWING, maxRotationDeg: 50 as Degrees }),
    ]
    const groups = groupsOf(arrays, poses)
    expect(groups.length).toBeGreaterThan(poses)
    arrays.forEach((array) => {
      const all = [...counted].map((hour) => rotationAt(array, hour))
      const step = (Math.max(...all) - Math.min(...all)) / poses
      for (const group of groups) {
        const own = group.hours.map((hour) => rotationAt(array, hour))
        if (own.length > 0) {
          expect(Math.max(...own) - Math.min(...own)).toBeLessThanOrEqual(step + 1e-9)
        }
      }
    })
  })

  it('has "All day" panels face one way in the morning and the other in the afternoon', () => {
    const array = arrayWith(ALL_DAY)
    const poses = holding(groupsOf([array], 5)).map((group) =>
      rotationAt(array, group.poseHour as number),
    )
    // groups near both stops, which stand at 60 degrees
    expect(Math.min(...poses)).toBeLessThan(-50)
    expect(Math.max(...poses)).toBeGreaterThan(50)
  })

  describe('the sky view factor, read with the panels at rest', () => {
    const level = (array: PvArray, hour: number | null): number =>
      hour === null
        ? 0
        : Math.abs(
            rotationAt(array, hour) -
              trackerRotationDeg(array, NIGHT_ELEVATION_DEG, 0 as Degrees, LATITUDE),
          )

    it('is carried by exactly one group, in every case', () => {
      for (const trackers of [
        [FOLLOWING],
        [ALL_DAY],
        [FOLLOWING, ALL_DAY],
        [DUAL],
        [DUAL, FOLLOWING],
      ]) {
        for (const poses of [1, 2, 3, 5, 9]) {
          const groups = groupsOf(trackers.map(arrayWith), poses)
          expect(groups.filter((group) => group.carriesSkyViewFactor)).toHaveLength(1)
        }
      }
    })

    it('goes to a group posed within half a degree of level, with no group added', () => {
      const array = arrayWith(FOLLOWING)
      // three intervals: the middle one holds the hours the panels stand near level in
      const groups = groupsOf([array], 3)
      expect(groups).toHaveLength(3)
      expect(holding(groups)).toHaveLength(3)
      const carrier = groups.find((group) => group.carriesSkyViewFactor)
      expect(carrier).toBe(groups[1])
      expect(level(array, carrier?.poseHour ?? null)).toBeLessThanOrEqual(0.5)
    })

    it('adds a group posed at night, holding no hour, when none stands level', () => {
      const array = arrayWith(FOLLOWING)
      const groups = groupsOf([array], 2)
      // two intervals either side of the middle: neither group stands level
      expect(holding(groups)).toHaveLength(2)
      for (const group of holding(groups)) {
        expect(level(array, group.poseHour)).toBeGreaterThan(0.5)
        expect(group.carriesSkyViewFactor).toBe(false)
      }
      expect(groups).toHaveLength(3)
      expect(groups[2]).toEqual({ hours: [], poseHour: null, carriesSkyViewFactor: true })
    })

    it('stands every tracking mode level with the sun below the horizon', () => {
      const dual: TrackerConfig = {
        mode: 'dual-axis',
        maxRotationDeg: 60 as Degrees,
        minElevationDeg: 5 as Degrees,
      }
      const tilted: TrackerConfig = {
        ...FOLLOWING,
        mode: 'single-axis-tilted',
        axisTiltDeg: 20 as Degrees,
      }
      for (const tracker of [FOLLOWING, ALL_DAY, dual, tilted]) {
        expect(
          trackerRotationDeg(arrayWith(tracker), NIGHT_ELEVATION_DEG, 0 as Degrees, LATITUDE),
        ).toBe(0)
      }
    })
  })

  it('refuses a number of poses that is not a positive integer', () => {
    for (const poses of [0, -1, 2.5, Number.NaN]) {
      expect(() => groupsOf([arrayWith(FOLLOWING)], poses)).toThrow(RangeError)
    }
  })

  it('has one pose for a tracking array that never turns, whatever the number of poses', () => {
    // a stop of zero holds every hour at one rotation, which one interval holds
    const stuck: TrackerConfig = { ...FOLLOWING, maxRotationDeg: 0 as Degrees }
    expect(holding(groupsOf([arrayWith(stuck)], 9))).toHaveLength(1)
  })

  it('splits into fewer intervals until the groups fit the cap, and still places every hour once', () => {
    // two arrays at right angles make a cell of each pair of intervals they occupy
    const arrays = [
      arrayWith(FOLLOWING),
      arrayWith({ ...FOLLOWING, axisAzimuthDeg: 90 as Degrees }),
    ]
    const cap = 20
    expect(groupsOf(arrays, 18).length).toBeGreaterThan(cap)
    const capped = groupsOf(arrays, 18, cap)
    expect(capped.length).toBeLessThanOrEqual(cap)
    expect(placedHours(capped)).toEqual([...counted])
    // the groups are those of the largest number of intervals that fit, and that is under 18
    let fitting = 18
    while (groupsOf(arrays, fitting).length > cap) fitting -= 1
    expect(fitting).toBeLessThan(18)
    expect(capped).toEqual(groupsOf(arrays, fitting))
  })

  it('takes the most intervals that fit the cap, though one fewer may not', () => {
    // on a sun-following array and an "All day" one, 11 intervals make 31 groups and 12 make 29, so
    // a cap of 30 takes 12, where a count searched upward from 1 would stop short of it
    const arrays = [arrayWith(FOLLOWING), arrayWith(ALL_DAY)]
    expect(groupsOf(arrays, 11).length).toBeGreaterThan(30)
    expect(groupsOf(arrays, 12).length).toBeLessThanOrEqual(30)
    expect(groupsOf(arrays, 18, 30)).toEqual(groupsOf(arrays, 12))
  })

  it('keeps the poses of a plot whose groups fit the cap', () => {
    const arrays = [arrayWith(FOLLOWING)]
    const whole = groupsOf(arrays, 18)
    expect(holding(whole)).toHaveLength(18)
    expect(groupsOf(arrays, 18, 64)).toEqual(whole)
    // a plot of exactly as many groups as the cap allows fits, and one group over does not
    expect(groupsOf(arrays, 18, whole.length)).toEqual(whole)
    expect(groupsOf(arrays, 18, whole.length - 1).length).toBeLessThan(whole.length)
    // rows that never turn have the one group whatever the cap
    expect(groupsOf([arrayWith(FIXED)], 18, 2)).toEqual(groupsOf([arrayWith(FIXED)], 18))
  })

  it('holds any plot to a cap of 2, which one interval always fits', () => {
    const arrays = [180, 135, 90, 45].map((axisAzimuthDeg) =>
      arrayWith({ ...FOLLOWING, axisAzimuthDeg: axisAzimuthDeg as Degrees }),
    )
    expect(groupsOf(arrays, 18).length).toBeGreaterThan(500)
    const groups = groupsOf(arrays, 18, 2)
    expect(groups.length).toBeLessThanOrEqual(2)
    expect(placedHours(groups)).toEqual([...counted])
  })

  /**
   * A dual-axis array turns in azimuth as well as in tilt, so its cell has two digits, the tilt and
   * the way the panel faces, each split into the same number of intervals. The panel lies level
   * below its lowest elevation, where its facing means nothing, so those hours share a cell
   */
  describe('a dual-axis array', () => {
    const array = arrayWith(DUAL)
    const levelAt = (hour: number): boolean => rotationAt(array, hour) === 0
    const facingAt = (hour: number): number =>
      surfaceOrientation(
        array,
        at(sun.geometricElevationDeg, hour) as Degrees,
        at(sun.azimuthDeg, hour) as Degrees,
        LATITUDE,
      ).surfaceAzimuthDeg
    const tracking = [...counted].filter((hour) => !levelAt(hour))

    it('has a level pose for part of the year and a tracking pose for the rest', () => {
      expect(tracking.length).toBeGreaterThan(3500)
      expect(counted.length - tracking.length).toBeGreaterThan(50)
      // facing the sun's own azimuth while it tracks
      for (const hour of tracking) {
        const off = ((((facingAt(hour) - at(sun.azimuthDeg, hour)) % 360) + 540) % 360) - 180
        expect(Math.abs(off)).toBeLessThan(1e-9)
      }
    })

    it('splits the tilt and the facing into equal intervals, one group in each pair', () => {
      const poses = 5
      const tilts = [...counted].map((hour) => rotationAt(array, hour))
      const lowestTilt = Math.min(...tilts)
      const tiltStep = (Math.max(...tilts) - lowestTilt) / poses
      // the sun here never passes north of the zenith, so the facing's range doesn't wrap
      const facings = tracking.map(facingAt)
      const lowestFacing = Math.min(...facings)
      const facingStep = (Math.max(...facings) - lowestFacing) / poses
      const intervalOf = (value: number, lowest: number, step: number): number =>
        Math.min(poses - 1, Math.floor((value - lowest) / step))
      const cells = new Set<string>()
      for (const group of holding(groupsOf([array], poses))) {
        const own = group.hours.filter((hour) => !levelAt(hour))
        if (own.length === 0) continue
        const pairs = new Set(
          own.map(
            (hour) =>
              `${intervalOf(rotationAt(array, hour), lowestTilt, tiltStep)},${intervalOf(facingAt(hour), lowestFacing, facingStep)}`,
          ),
        )
        // every tracking hour of a group is in one pair of intervals, and no two groups share one
        expect(pairs.size).toBe(1)
        const [pair] = [...pairs]
        expect(cells.has(pair as string)).toBe(false)
        cells.add(pair as string)
      }
      // more than a single angle's five, and fewer than the 25 cells the pairs allow
      expect(cells.size).toBeGreaterThan(poses)
      expect(cells.size).toBeLessThanOrEqual(poses * poses)
    })

    it('holds the level hours in one group, and nothing else but hours near level', () => {
      const withLevel = holding(groupsOf([array], 9)).filter((group) => group.hours.some(levelAt))
      expect(withLevel).toHaveLength(1)
      for (const hour of withLevel[0]?.hours ?? []) {
        expect(rotationAt(array, hour)).toBeLessThan(60 / 9)
      }
    })

    it('makes more groups than a sun-following row at the same number of poses', () => {
      for (const poses of [3, 5, 9]) {
        const dual = holding(groupsOf([array], poses)).length
        const following = holding(groupsOf([arrayWith(FOLLOWING)], poses)).length
        expect(dual).toBeGreaterThan(2 * following)
      }
    })

    it('makes the groups of one array from two that face the same way', () => {
      const one = groupsOf([array], 9)
      const two = groupsOf([array, arrayWith(DUAL)], 9)
      expect(two.map((group) => group.hours)).toEqual(one.map((group) => group.hours))
    })

    it('reads the facing round the circular mean, so the sun crossing 0 or 360 splits no group', () => {
      // turn every azimuth the same way: the panel's poses are the same set of poses, turned, so
      // the groups hold the same hours, whether the turn takes the sun's path across north or not
      const groups = groupsOf([array], 9).map((group) => group.hours)
      for (const turn of [37, 90, 180, 270, 330]) {
        const turned = {
          geometricElevationDeg: sun.geometricElevationDeg,
          azimuthDeg: Float32Array.from(sun.azimuthDeg, (azimuth) => (azimuth + turn) % 360),
        }
        const found = groupSkyHours([array], counted, turned, dhiWM2, LATITUDE, 9).map(
          (group) => group.hours,
        )
        expect(found, `turned by ${String(turn)}`).toEqual(groups)
      }
    })

    it('counts the combined cells against the cap, and splits both angles into fewer intervals', () => {
      const arrays = [array]
      const cap = 64
      // the poses of one array are over the cap, which a level array's never are
      expect(groupsOf(arrays, 18).length).toBeGreaterThan(cap)
      const capped = groupsOf(arrays, 18, cap)
      expect(capped.length).toBeLessThanOrEqual(cap)
      expect(placedHours(capped)).toEqual([...counted])
      let fitting = 18
      while (groupsOf(arrays, fitting).length > cap) fitting -= 1
      // the groups are those of the most intervals that fit, and that's well under 18
      expect(fitting).toBeLessThan(18)
      expect(fitting).toBeGreaterThan(5)
      expect(capped).toEqual(groupsOf(arrays, fitting))
      // and a level array, whose cell has one angle, makes no more groups than it has intervals
      expect(groupsOf([arrayWith(FOLLOWING)], 18).length).toBeLessThanOrEqual(19)
    })

    it('is posed at one of its own hours, level for the level group and tilted for the rest', () => {
      for (const group of holding(groupsOf([array], 9))) {
        expect(group.hours).toContain(group.poseHour as number)
      }
      const carrier = groupsOf([array], 9).find((group) => group.carriesSkyViewFactor)
      expect(carrier).toBeDefined()
      const poseHour = carrier?.poseHour
      expect(
        poseHour === null || poseHour === undefined ? 0 : rotationAt(array, poseHour),
      ).toBeLessThanOrEqual(0.5)
    })

    it('rests only in an hour it lies level in, with the sun 0.2 degrees from the zenith too', () => {
      // the panel turns 0.2 degrees to face that sun, which is inside the half degree a level pose
      // allows, and the other two hours stand well off level
      const overhead = {
        geometricElevationDeg: Float32Array.from([89.8, 89.8, 60, 30]),
        azimuthDeg: Float32Array.from([90, 92, 120, 100]),
      }
      const groups = groupSkyHours(
        [array],
        [0, 1, 2, 3],
        overhead,
        Float32Array.from([100, 100, 100, 100]),
        LATITUDE,
        18,
      )
      expect(groups).toHaveLength(5)
      expect(groups[4]).toEqual({ hours: [], poseHour: null, carriesSkyViewFactor: true })
      expect(groups.slice(0, 4).some((group) => group.carriesSkyViewFactor)).toBe(false)
    })
  })

  it('refuses a cap under 2, or one that is not a number', () => {
    for (const cap of [1, 0, -1, Number.NaN]) {
      expect(() => groupsOf([arrayWith(FOLLOWING)], 18, cap)).toThrow(RangeError)
      // a plot with no tracking array is refused too
      expect(() => groupsOf([], 18, cap)).toThrow(RangeError)
    }
  })
})
