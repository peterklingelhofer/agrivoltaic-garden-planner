import { getPosition, getTimes } from 'suncalc'
import { at, MONTH_LENGTH_DAYS, MONTH_START_DAY, monthOfDay } from '../data/util'
import { spaPosition } from '../sim/solar'
import { utcOffsetMinutesAt } from '../sim/timezone'
import type { LatLon } from '../types/geo'
import type { Site } from '../types/site'
import {
  celsius,
  meters,
  millibars,
  type DayOfYear,
  type EpochMillis,
  type Meters,
} from '../types/units'
import { attempt } from './safe'

/**
 * The calendar's own count of days, 1 to 366. The snow on the ground reads it, as the PV chain's
 * snow series reads the same count off the weather's own timestamps. A planting's days and the
 * weather's are `weatherDayOfYear`'s 365
 */
export const dayOfYearUtc = (millis: number): DayOfYear => {
  const start = Date.UTC(new Date(millis).getUTCFullYear(), 0, 1)
  return (Math.floor((millis - start) / 86_400_000) + 1) as DayOfYear
}

/**
 * The day of the 365-day year a date reads, 1 to 365: the year a planting's days and the
 * weather's are both counted on. The weather has no February 29 (`stackByYear` in
 * `src/data/tmy.ts` drops it), so a date reads the day with the same month and date, which in a
 * leap year is the day of year less one from March 1 on. The play page's `sceneTime` lays a
 * season day on its date by the same table, so the day it draws reads that day's weather.
 * February 29 reads as February 28: that keeps the leap day in February, the clamp
 * `dayOfYearFrom` in `src/ui/calendar.ts` makes for a February date past the 28th
 */
export const weatherDayOfYear = (millis: number): DayOfYear => {
  const date = new Date(millis)
  const month = date.getUTCMonth()
  const dayOfMonth = Math.min(date.getUTCDate(), at(MONTH_LENGTH_DAYS, month))
  return (at(MONTH_START_DAY, month) + dayOfMonth) as DayOfYear
}

/**
 * The day of the year on the garden's own clock, which "what to do next" is dated from. The UTC
 * day runs a day ahead every evening west of Greenwich and a day behind every morning far east of
 * it. Before a site has resolved there is no zone to read, so it's the UTC day. It's a day of
 * the 365-day year every job is dated on, so today and a job are counted on one year, and the
 * label names today's date in a leap year as well, with February 29 read as February 28
 */
export const dayOfYearAt = (millis: EpochMillis, site: Site | null): DayOfYear => {
  if (site === null) return weatherDayOfYear(millis)
  const offsetMinutes = utcOffsetMinutesAt(site.timezone, millis, site.utcOffsetHours * 60)
  return weatherDayOfYear(millis + offsetMinutes * 60_000)
}

/**
 * The same day and hour, in another calendar year: what the scene's clock does when a season is
 * run on a year that happened (Decision Record 14.1).
 *
 * The day is kept and only the year moves, because the season being simulated is a whole year
 * and the grower is looking at whatever moment of it they had scrubbed to. February 29 in a year
 * that has no February 29 becomes March 1, which is `setUTCFullYear`'s own rounding and is the
 * right one: there was no such day in that year to draw
 */
export const atCalendarYear = (millis: EpochMillis, year: number): EpochMillis => {
  const moved = new Date(millis)
  moved.setUTCFullYear(year)
  return moved.getTime() as EpochMillis
}

/**
 * The same year and the same hour, on the date of a day of the 365-day year: the sun scrubber's
 * and the season sweep's own arithmetic, and the inverse of `weatherDayOfYear`. A day lands on
 * its month and date by the table `sceneTime` in `src/play/session.ts` lays a season day with, so
 * day 60 is March 1 and day 365 is December 31 in a leap year as in a common one, and no day
 * lands on February 29
 */
export const atDayOfYear = (millis: EpochMillis, day: number): EpochMillis => {
  const date = new Date(millis)
  const month = monthOfDay(day - 1)
  return Date.UTC(
    date.getUTCFullYear(),
    month - 1,
    day - at(MONTH_START_DAY, month - 1),
    date.getUTCHours(),
    date.getUTCMinutes(),
  ) as EpochMillis
}

export type SunSource = 'nrel-spa' | 'suncalc-fallback'

export interface SunState {
  readonly elevationDeg: number
  readonly apparentElevationDeg: number
  readonly azimuthDeg: number
  readonly x: number
  readonly y: number
  readonly z: number
  readonly daylight: boolean
  readonly source: SunSource
  readonly note: string | null
}

const DEG = Math.PI / 180

// Single source of truth: sky, shadows and the DLI overlay all read this vector.
// x east, y up, z south, matching the scene basis in geom.ts
export const sunVector = (
  elevationDeg: number,
  azimuthDeg: number,
): readonly [number, number, number] => {
  const el = elevationDeg * DEG
  const az = azimuthDeg * DEG
  return [Math.cos(el) * Math.sin(az), Math.sin(el), -Math.cos(el) * Math.cos(az)]
}

const fromAngles = (
  elevationDeg: number,
  apparentElevationDeg: number,
  azimuthDeg: number,
  source: SunSource,
  note: string | null,
): SunState => {
  const [x, y, z] = sunVector(elevationDeg, azimuthDeg)
  return {
    elevationDeg,
    apparentElevationDeg,
    azimuthDeg: ((azimuthDeg % 360) + 360) % 360,
    x,
    y,
    z,
    daylight: apparentElevationDeg > 0,
    source,
    note,
  }
}

export const sunAt = (
  location: LatLon,
  utcMillis: EpochMillis,
  elevationM: Meters = meters(0),
): SunState => {
  const spa = attempt(() =>
    spaPosition(utcMillis, {
      location,
      elevationM,
      pressureMb: millibars(1013.25),
      temperatureC: celsius(12),
    }),
  )
  if (spa.ok) {
    return fromAngles(
      spa.value.geometricElevationDeg,
      spa.value.apparentElevationDeg,
      spa.value.azimuthDeg,
      'nrel-spa',
      null,
    )
  }
  const position = getPosition(new Date(utcMillis), location.latitudeDeg, location.longitudeDeg)
  const elevationDeg = (position.altitude * 180) / Math.PI
  const azimuthDeg = (position.azimuth * 180) / Math.PI + 180
  return fromAngles(
    elevationDeg,
    elevationDeg,
    azimuthDeg,
    'suncalc-fallback',
    "The precise sun-position model (NREL SPA) is unavailable, so the shadows drawn use SunCalc's approximate sun position",
  )
}

export interface DayChrome {
  readonly sunriseMillis: number | null
  readonly sunsetMillis: number | null
  readonly solarNoonMillis: number | null
}

const finiteTime = (date: Date | null | undefined): number | null =>
  date && Number.isFinite(date.getTime()) ? date.getTime() : null

export const dayChrome = (location: LatLon, utcMillis: EpochMillis): DayChrome => {
  const times = attempt(() =>
    getTimes(new Date(utcMillis), location.latitudeDeg, location.longitudeDeg),
  )
  if (!times.ok) return { sunriseMillis: null, sunsetMillis: null, solarNoonMillis: null }
  return {
    sunriseMillis: finiteTime(times.value.sunrise),
    sunsetMillis: finiteTime(times.value.sunset),
    solarNoonMillis: finiteTime(times.value.solarNoon),
  }
}
